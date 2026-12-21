//! The application without a window: one thread owns the session, the machine driver and the
//! data folder. A shell (Tauri) forwards calls in and events out.

mod api;
mod types;

pub use types::*;

use caldera_core::model::{LinkKind, MachineRef, Roast};
use caldera_core::profile::runs_the_same;
use caldera_core::rules::Rule;
use caldera_core::session::{Effect, Notice, Phase, Session, Setup};
use caldera_core::settings::{MachineConfig, Settings};
use caldera_core::thermal::Reference;
use caldera_machine::definition::{self, Definition};
use caldera_machine::fake::FakeRoaster;
use caldera_machine::{driver, ConnectionState, DriverConfig, DriverEvent, DriverHandle, LinkRequest, Registry};
use caldera_store::{Profile, ProfileVersion, RoastSummary, Store};
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Arc;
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
    /// The plan made by Roast again, while it is the selected profile.
    roast_plan: Option<Profile>,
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
    /// Set while developing against a pretend roaster.
    sim: Option<FakeRoaster>,
    simulating: bool,
    /// Roaster files in the data folder that could not be used.
    machine_problems: Vec<String>,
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

/// The built-in roasters and any added to the data folder, with what was wrong with the rest.
fn roasters(store: &Store) -> (Registry, Vec<String>) {
    let mut registry = Registry::default();
    let mut problems = Vec::new();
    for definition in definition::built_in() {
        registry.register(Arc::new(definition));
    }
    for (file, contents) in store.roaster_files() {
        let added = contents.map_err(|e| e.to_string()).and_then(|json| Definition::parse(&json)).and_then(|d| {
            let id = d.id.clone();
            if registry.register(Arc::new(d)) {
                Ok(())
            } else {
                Err(format!("there is already a roaster with the id {id}"))
            }
        });
        if let Err(problem) = added {
            problems.push(format!("{file}: {problem}"));
        }
    }
    (registry, problems)
}

/// How long ago beans last came out of this machine, in seconds, and which batch of its
/// session that was, so that restarting the app does not forget the drum is still hot.
fn last_drop<'a>(roasts: impl Iterator<Item = &'a Roast>, machine: &str) -> Option<(f64, u32)> {
    let now = chrono::Local::now();
    roasts
        .filter(|r| r.machine.id == machine)
        .filter_map(|r| {
            let started = chrono::DateTime::parse_from_rfc3339(&r.started_at).ok()?;
            let drop = r.event(caldera_core::model::EventType::Drop)?.t;
            let ago = (now.timestamp_millis() - started.timestamp_millis()) as f64 / 1000.0 - drop;
            Some((ago, r.pre_charge.as_ref().map_or(1, |p| p.batch_in_session)))
        })
        .filter(|&(ago, _)| ago >= 0.0)
        .min_by(|a, b| a.0.total_cmp(&b.0))
}

/// Used before a roaster has been chosen.
fn first_id(registry: &Registry) -> String {
    registry.descriptors().first().map(|d| d.id.clone()).unwrap_or_default()
}

impl App {
    fn new(config: Config, sink: Sink, tx: Sender<Msg>) -> io::Result<App> {
        let store = Store::open(config.data_dir)?;
        let settings = store.load_settings()?;
        let rules = store.load_rules()?;
        let profiles = store.load_profiles()?;
        let (registry, machine_problems) = roasters(&store);
        let chosen = settings.machine.as_ref().map(|m| m.id.clone()).unwrap_or_else(|| first_id(&registry));
        let specs = registry.get(&chosen).map(|m| m.descriptor().controls).unwrap_or_default();
        let mut session = Session::new(specs, settings.clone(), rules.clone());
        let saved = store.roasts();
        let unsaved = store.unsaved();
        if let Some((ago, batch)) = last_drop(saved.iter().chain(unsaved.iter().map(|u| &u.1)), &chosen) {
            // The session's clock starts now.
            session.remember_drop(-ago, batch);
        }
        let roasts: Vec<RoastSummary> = saved.iter().map(RoastSummary::from).collect();
        if let Some(last) = roasts.first() {
            let mut setup = session.setup().clone();
            setup.coffee = last.coffee.clone();
            session.set_setup(setup, None);
        }
        let speed = config.simulate.unwrap_or(1.0).max(0.1);
        let mut app = App {
            store,
            settings,
            rules,
            profiles,
            roast_plan: None,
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
            sim: None,
            simulating: config.simulate.is_some(),
            machine_problems,
            sink,
            tx,
            meta: None,
            last_autosave: Instant::now(),
            sent_samples: 0,
            unsaved,
        };
        app.record_versions();
        Ok(app)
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
        let now = self.now();
        let effects = self.session.on_connection(now, false);
        self.run(effects);
    }

    /// True if the running driver is already doing what is asked, so that restarting it would
    /// only drop a link that works or delay one that is being made.
    fn is_current(&self, machine: &MachineConfig) -> bool {
        let connected = self.connection == ConnectionState::Connected;
        self.driver.is_some()
            && self.connection != ConnectionState::Disconnected
            && self.active.as_ref().is_some_and(|now| {
                let same_place = now.port == machine.port
                    || (connected && (machine.port.is_none() || machine.port == self.endpoint));
                now.id == machine.id && now.link == machine.link && same_place
            })
    }

    fn connect(&mut self, machine: MachineConfig) {
        if self.is_current(&machine) {
            self.emit_state();
            return;
        }
        // Not waited for here: this thread has to keep answering while the old attempt ends.
        let previous = self.driver.take().map(DriverHandle::retire);
        self.stop_driver();
        // The pretend roaster keeps its state across reconnects, as a real one does.
        let new_machine = self.active.as_ref().is_none_or(|now| now.id != machine.id);
        self.active = Some(machine.clone());
        let Some(found) = self.registry.get(&machine.id) else {
            self.notice(Notice::Error { message: format!("Unknown roaster: {}", machine.id) });
            return;
        };
        self.session.set_specs(found.descriptor().controls);
        if self.simulating && (new_machine || self.sim.is_none()) {
            self.sim = found.simulator(self.speed);
        }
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
                self.driver = Some(driver::spawn_after(previous, connector, config, move |event| {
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
        let before = self.session.phase();
        let effects = match event {
            DriverEvent::State { state, endpoint } => {
                self.connection = state;
                self.endpoint = endpoint;
                if state == ConnectionState::Connected {
                    self.remember_port();
                }
                self.session.on_connection(now, state == ConnectionState::Connected)
            }
            DriverEvent::Reading(reading) => self.session.on_reading(now, reading),
            DriverEvent::WriteConfirmed { channel, value } => {
                self.session.write_confirmed(channel, value);
                Vec::new()
            }
            DriverEvent::WriteFailed { channel, value } => self.session.write_failed(channel, value),
        };
        self.run(effects);
        self.follow_phase(before);
        self.emit_state();
    }

    /// Looks after the roast file when the phase changes, whether the user or a reading did it.
    fn follow_phase(&mut self, before: Phase) {
        match (before, self.session.phase()) {
            (Phase::Idle | Phase::Preheating, Phase::Roasting) => self.started_roast(),
            (Phase::Roasting, Phase::Cooling) => {
                if let Some(sim) = &self.sim {
                    sim.drop_beans();
                }
                self.autosave();
            }
            // It was not a charge after all.
            (Phase::Roasting, Phase::Preheating) => {
                self.clear_current_autosave();
                if let Some(sim) = &self.sim {
                    sim.remove_beans();
                }
            }
            _ => {}
        }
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
        let id = config.map_or_else(|| first_id(&self.registry), |m| m.id.clone());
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
            simulated: self.simulating,
        }
    }

    fn library(&self) -> Library {
        Library {
            settings: self.settings.clone(),
            rules: self.rules.clone(),
            profiles: self.profiles.iter().chain(&self.roast_plan).cloned().collect(),
            roasts: self.roasts.clone(),
            machines: self.registry.descriptors(),
            machine_problems: self.machine_problems.clone(),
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

    /// Keeps the versions of a saved profile in step with what it now runs. A version that has
    /// been roasted is never changed: the next edit makes a new one. Until then edits amend it.
    fn record_version(&mut self, id: &str) -> io::Result<()> {
        let Some(at) = self.profiles.iter().position(|p| p.id == id) else { return Ok(()) };
        let mut profile = self.profiles[at].clone();
        let rules: Vec<Rule> = self.rules.iter().filter(|r| r.set == id).cloned().collect();
        let mut history = self.store.profile_versions(id)?;
        let latest = history.pop();
        let same = |v: &ProfileVersion| runs_the_same((&v.profile, &v.rules), (&profile, &rules));
        let mut write = true;
        if let Some(latest) = &latest {
            let revision = latest.profile.revision;
            if same(latest) {
                (profile.revision, write) = (revision, false);
            } else if self.was_roasted(id, revision) {
                profile.revision = revision + 1;
            } else if let Some(before) = history.last().filter(|v| same(v)) {
                // The edits since were all taken back.
                (profile.revision, write) = (before.profile.revision, false);
                self.store.delete_profile_version(id, revision)?;
            } else {
                profile.revision = revision;
            }
        }
        if write {
            let saved_at = chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false);
            self.store.save_profile_version(&ProfileVersion { saved_at, profile: profile.clone(), rules })?;
        }
        if profile.revision != self.profiles[at].revision {
            self.store.save_profile(&profile)?;
            self.profiles[at] = profile;
        }
        Ok(())
    }

    /// For profiles saved before versions, or changed on disk. One that cannot be recorded must
    /// not keep the app from opening; saving it says why.
    fn record_versions(&mut self) {
        let ids: Vec<String> = self.profiles.iter().map(|p| p.id.clone()).collect();
        for id in ids {
            if let Err(e) = self.record_version(&id) {
                eprintln!("could not keep a version of profile {id}: {e}");
            }
        }
    }

    fn was_roasted(&self, id: &str, revision: u32) -> bool {
        // Roasts from before versions were recorded count against the first.
        let of = |profile: Option<&str>, r: Option<u32>| profile == Some(id) && r.unwrap_or(1) == revision;
        self.roasts.iter().any(|r| of(r.profile_id.as_deref(), r.profile_revision))
            || self.unsaved.iter().any(|(_, r)| of(r.profile_id.as_deref(), r.profile_revision))
            || self.session.charged_profile() == Some((id, revision))
    }

    fn profile(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().chain(&self.roast_plan).find(|p| p.id == id)
    }

    fn apply_setup(&mut self, mut setup: Setup) {
        setup.profile_id = setup.profile_id.filter(|id| self.profile(id).is_some());
        // The plan is for the roast it was made for: choosing anything else lets it go.
        if self.roast_plan.as_ref().is_some_and(|p| setup.profile_id.as_deref() != Some(&p.id)) {
            self.roast_plan = None;
            self.emit_library();
        }
        let profile = setup.profile_id.as_deref().and_then(|id| self.profile(id)).cloned();
        setup.reference_roast_id = profile.as_ref().and_then(|p| p.reference_roast_id.clone());
        // Another roaster's temperatures say nothing about this one's.
        let machine = self.machine_ref().id;
        let reference = setup.reference_roast_id.as_deref().and_then(|id| self.store.roast(id));
        self.session
            .set_reference(reference.filter(|r| r.machine.id == machine).as_ref().and_then(Reference::from_roast));
        let effects = self.session.set_setup(setup, profile);
        self.run(effects);
    }
}
