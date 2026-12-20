//! The application without a window: one thread owns the session, the machine driver and the
//! data folder. A shell (Tauri) forwards calls in and events out.

mod api;
mod types;

pub use types::*;

use caldera_core::model::{LinkKind, MachineRef, Roast};
use caldera_core::rules::Rule;
use caldera_core::session::{Effect, Notice, Phase, Session, Setup};
use caldera_core::settings::{MachineConfig, Settings};
use caldera_kaleido::fake::FakeKaleido;
use caldera_kaleido::{KaleidoM2Lite, M2_LITE};
use caldera_machine::{driver, ConnectionState, DriverConfig, DriverEvent, DriverHandle, LinkRequest, Registry};
use caldera_store::{Profile, RoastSummary, Store};
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_millis(250);
const AUTOSAVE_EVERY: Duration = Duration::from_secs(5);

pub struct Config {
    pub data_dir: PathBuf,
    /// Development only: use a pretend roaster, running this many times faster than real time.
    pub simulate: Option<f64>,
}

pub type Sink = Box<dyn Fn(AppEvent) + Send>;

enum Msg {
    Driver(u64, DriverEvent),
    Run(Box<dyn FnOnce(&mut App) + Send>),
    Stop,
}

struct RoastMeta {
    /// Names the autosave file.
    key: String,
    batch: u32,
    started_at: String,
}

pub struct App {
    store: Store,
    settings: Settings,
    rules: Vec<Rule>,
    profiles: Vec<Profile>,
    roasts: Vec<RoastSummary>,
    session: Session,
    registry: Registry,
    driver: Option<DriverHandle>,
    /// Events from a replaced driver are ignored.
    generation: u64,
    connection: ConnectionState,
    endpoint: Option<String>,
    /// The machine being talked to, which onboarding sets before it is saved.
    active: Option<MachineConfig>,
    started: Instant,
    speed: f64,
    sim: Option<FakeKaleido>,
    sink: Sink,
    tx: Sender<Msg>,
    meta: Option<RoastMeta>,
    last_autosave: Instant,
    sent_samples: usize,
    unsaved: Vec<(String, Roast)>,
}

/// A handle to the application thread. Dropping it shuts the machine link down cleanly.
pub struct AppHandle {
    tx: Sender<Msg>,
    thread: std::sync::Mutex<Option<JoinHandle<()>>>,
}

impl AppHandle {
    pub fn start(config: Config, sink: Sink) -> io::Result<AppHandle> {
        let (tx, rx) = mpsc::channel();
        let mut app = App::new(config, sink, tx.clone())?;
        let thread = std::thread::Builder::new().name("caldera-app".into()).spawn(move || {
            app.autoconnect();
            let mut next_tick = Instant::now() + TICK;
            loop {
                match rx.recv_timeout(next_tick.saturating_duration_since(Instant::now())) {
                    Ok(Msg::Driver(generation, event)) => app.on_driver(generation, event),
                    Ok(Msg::Run(f)) => f(&mut app),
                    Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                if Instant::now() >= next_tick {
                    app.tick();
                    next_tick = Instant::now() + TICK;
                }
            }
            app.stop_driver();
        })?;
        Ok(AppHandle { tx, thread: std::sync::Mutex::new(Some(thread)) })
    }

    /// Runs `f` on the application thread and returns its result.
    pub fn call<R: Send + 'static>(&self, f: impl FnOnce(&mut App) -> R + Send + 'static) -> Result<R, String> {
        let (tx, rx) = mpsc::channel();
        let stopped = || "The application is shutting down".to_string();
        self.tx
            .send(Msg::Run(Box::new(move |app| {
                let _ = tx.send(f(app));
            })))
            .map_err(|_| stopped())?;
        rx.recv().map_err(|_| stopped())
    }

    pub fn stop(&self) {
        let _ = self.tx.send(Msg::Stop);
        if let Some(t) = self.thread.lock().ok().and_then(|mut t| t.take()) {
            let _ = t.join();
        }
    }
}

impl Drop for AppHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

impl App {
    fn new(config: Config, sink: Sink, tx: Sender<Msg>) -> io::Result<App> {
        let store = Store::open(config.data_dir)?;
        let settings = store.load_settings()?;
        let rules = store.load_rules()?;
        let profiles = store.load_profiles()?;
        let mut registry = Registry::default();
        registry.register(KaleidoM2Lite);
        let specs = registry.get(M2_LITE).map(|m| m.descriptor().controls).unwrap_or_default();
        let mut session = Session::new(specs, settings.clone(), rules.clone());
        let roasts: Vec<RoastSummary> = store.roasts().iter().map(RoastSummary::from).collect();
        if let Some(last) = roasts.first() {
            let mut setup = session.setup().clone();
            setup.coffee = last.coffee.clone();
            session.set_setup(setup);
        }
        let unsaved = store.unsaved();
        let speed = config.simulate.unwrap_or(1.0).max(0.1);
        Ok(App {
            store,
            settings,
            rules,
            profiles,
            roasts,
            session,
            registry,
            driver: None,
            generation: 0,
            connection: ConnectionState::Disconnected,
            endpoint: None,
            active: None,
            started: Instant::now(),
            speed,
            sim: config.simulate.map(|_| FakeKaleido::new(speed)),
            sink,
            tx,
            meta: None,
            last_autosave: Instant::now(),
            sent_samples: 0,
            unsaved,
        })
    }

    /// Seconds on the session's clock.
    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * self.speed
    }

    fn autoconnect(&mut self) {
        if let Some(machine) = self.settings.machine.clone() {
            self.connect(machine);
        }
    }

    fn stop_driver(&mut self) {
        self.generation += 1;
        self.driver = None; // dropping joins the thread and runs the machine's shutdown
        self.connection = ConnectionState::Disconnected;
        self.endpoint = None;
        self.session.on_connection(false);
    }

    fn connect(&mut self, machine: MachineConfig) {
        self.stop_driver();
        self.active = Some(machine.clone());
        let Some(found) = self.registry.get(&machine.id) else {
            self.notice(Notice::Error { message: format!("Unknown roaster: {}", machine.id) });
            return;
        };
        self.session.set_specs(found.descriptor().controls);
        let connector = match &self.sim {
            Some(fake) => Ok(fake.connector()),
            None => found.connector(&LinkRequest { kind: machine.link, port: machine.port.clone() }),
        };
        match connector {
            Ok(connector) => {
                let (tx, generation) = (self.tx.clone(), self.generation);
                let poll = Duration::from_secs_f64((0.5 / self.speed).max(0.01));
                let config = DriverConfig { poll, ..DriverConfig::default() };
                self.connection = ConnectionState::Searching;
                self.driver = Some(driver::spawn(connector, config, move |event| {
                    let _ = tx.send(Msg::Driver(generation, event));
                }));
            }
            Err(e) => self.notice(Notice::Error { message: e.to_string() }),
        }
        self.emit_state();
    }

    fn on_driver(&mut self, generation: u64, event: DriverEvent) {
        if generation != self.generation {
            return;
        }
        let now = self.now();
        let effects = match event {
            DriverEvent::State { state, endpoint } => {
                self.connection = state;
                self.endpoint = endpoint;
                self.session.on_connection(state == ConnectionState::Connected);
                if state == ConnectionState::Connected {
                    self.remember_port();
                }
                Vec::new()
            }
            DriverEvent::Reading(reading) => self.session.on_reading(now, reading),
            DriverEvent::WriteConfirmed { channel, value } => {
                self.session.write_confirmed(channel, value);
                Vec::new()
            }
            DriverEvent::WriteFailed { channel, value } => self.session.write_failed(channel, value),
        };
        self.run(effects);
        self.emit_state();
    }

    fn remember_port(&mut self) {
        let (Some(port), None) = (self.endpoint.clone(), &self.sim) else { return };
        if let Some(m) = self.active.as_mut() {
            m.port = Some(port.clone());
        }
        let changed = self.settings.machine.as_mut().is_some_and(|m| {
            let changed = m.port.as_deref() != Some(&port);
            m.port = Some(port);
            changed
        });
        if changed {
            self.persist_settings();
        }
    }

    fn persist_settings(&mut self) {
        if let Err(e) = self.store.save_settings(&self.settings) {
            self.notice(Notice::Error { message: format!("Could not save settings: {e}") });
        }
    }

    fn tick(&mut self) {
        let effects = self.session.on_tick(self.now());
        self.run(effects);
        if self.last_autosave.elapsed() >= AUTOSAVE_EVERY {
            self.autosave();
        }
        // Keeps the timers moving even when no readings arrive.
        if self.session.phase() != Phase::Idle {
            self.emit_state();
        }
    }

    fn run(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Write { channel, value } => match &self.driver {
                    Some(driver) => driver.write(channel, value),
                    None => {
                        let failed = self.session.write_failed(channel, value);
                        self.run(failed);
                    }
                },
                Effect::Notice(n) => self.notice(n),
            }
        }
    }

    fn notice(&self, notice: Notice) {
        (self.sink)(AppEvent::Notice(notice));
    }

    fn machine_ref(&self) -> MachineRef {
        let config = self.active.as_ref().or(self.settings.machine.as_ref());
        let id = config.map_or(M2_LITE, |m| m.id.as_str()).to_string();
        let name = self.registry.get(&id).map_or_else(|| id.clone(), |m| m.descriptor().name);
        MachineRef { id, name, connection: config.map_or(LinkKind::Usb, |m| m.link) }
    }

    fn autosave(&mut self) {
        self.last_autosave = Instant::now();
        if !matches!(self.session.phase(), Phase::Roasting | Phase::Cooling) {
            return;
        }
        let Some(meta) = &self.meta else { return };
        let roast = self.session.roast_so_far(
            format!("r_{:03}", meta.batch),
            meta.batch,
            meta.started_at.clone(),
            self.machine_ref(),
        );
        if let Err(e) = self.store.autosave(&meta.key, &roast) {
            self.notice(Notice::Error { message: format!("Could not autosave the roast: {e}") });
        }
    }

    fn next_batch(&self) -> u32 {
        self.roasts.iter().map(|r| r.batch).max().map_or(1, |b| b + 1)
    }

    fn reload_roasts(&mut self) {
        self.roasts = self.store.roasts().iter().map(RoastSummary::from).collect();
    }

    fn state(&self) -> AppState {
        AppState {
            session: self.session.view(self.now()),
            connection: self.connection,
            endpoint: self.endpoint.clone(),
            ror: self.session.ror_series(),
            batch: self.meta.as_ref().map_or_else(|| self.next_batch(), |m| m.batch),
            recovery: self
                .unsaved
                .first()
                .map(|(_, r)| Recovery { started_at: r.started_at.clone(), coffee: r.coffee.clone() }),
            simulated: self.sim.is_some(),
        }
    }

    fn library(&self) -> Library {
        Library {
            settings: self.settings.clone(),
            rules: self.rules.clone(),
            profiles: self.profiles.clone(),
            roasts: self.roasts.clone(),
            machines: self.registry.descriptors(),
            data_dir: self.store.root().display().to_string(),
            data_bytes: self.store.size() as f64,
        }
    }

    fn emit_state(&mut self) {
        let samples = self.session.samples();
        let reset = samples.len() < self.sent_samples;
        let from = if reset { 0 } else { self.sent_samples };
        if reset || samples.len() > from {
            (self.sink)(AppEvent::Samples { reset, samples: samples[from..].to_vec() });
            self.sent_samples = samples.len();
        }
        (self.sink)(AppEvent::State(Box::new(self.state())));
    }

    fn emit_library(&self) {
        (self.sink)(AppEvent::Library(Box::new(self.library())));
    }

    fn started_roast(&mut self) {
        self.meta = Some(RoastMeta {
            key: chrono::Local::now().timestamp_millis().to_string(),
            batch: self.next_batch(),
            started_at: chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false),
        });
        if let Some(sim) = &self.sim {
            sim.charge();
        }
        self.autosave();
    }

    fn clear_current_autosave(&mut self) {
        if let Some(meta) = self.meta.take() {
            if let Err(e) = self.store.clear_autosave(&meta.key) {
                self.notice(Notice::Error { message: format!("Could not remove the autosave: {e}") });
            }
        }
    }

    fn save_roast(&mut self) -> Result<(), String> {
        let meta = self.meta.as_ref().ok_or("There is no roast to save")?;
        let roast = self
            .session
            .finish(format!("r_{:03}", meta.batch), meta.batch, meta.started_at.clone(), self.machine_ref())
            .ok_or("There is no roast to save")?;
        // On failure the roast stays on screen and in the autosave.
        self.store
            .save_roast(&roast, self.settings.ror_window_s)
            .map_err(|e| format!("Could not save the roast: {e}"))?;
        self.clear_current_autosave();
        self.session.reset();
        self.reload_roasts();
        self.notice(Notice::Saved { batch: roast.batch });
        self.emit_library();
        Ok(())
    }

    fn profile(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    fn apply_setup(&mut self, mut setup: Setup) {
        setup.profile_id = setup.profile_id.filter(|id| self.profile(id).is_some());
        setup.reference_roast_id =
            setup.profile_id.as_deref().and_then(|id| self.profile(id)).map(|p| p.reference_roast_id.clone());
        self.session.set_setup(setup);
    }
}
