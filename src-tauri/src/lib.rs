//! The desktop shell. It forwards commands to `caldera-app` and its events to the window.

mod speech;

use caldera_app::*;
use caldera_core::profile::ProfilePreview;
use caldera_core::quick::Setting;
use caldera_core::rules::Rule;
use caldera_core::settings::Settings;
use caldera_store::{Profile, ProfileVersion};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager, RunEvent, State};
use tauri_plugin_opener::OpenerExt;

const EVENT: &str = "caldera";
/// In the app's config folder: where the user moved the data folder to.
const DATA_DIR_POINTER: &str = "data-dir";

struct Backend(AppHandle);

type Out<T> = Result<T, String>;

impl Backend {
    fn call<R: Send + 'static>(&self, f: impl FnOnce(&mut App) -> R + Send + 'static) -> Out<R> {
        self.0.call(f)
    }
}

#[tauri::command(async)]
fn snapshot(backend: State<Backend>) -> Out<Snapshot> {
    backend.call(|a| a.snapshot())
}

#[tauri::command(async)]
fn dispatch(backend: State<Backend>, intent: Intent) -> Out<()> {
    backend.call(|a| a.dispatch(intent))?
}

#[tauri::command(async)]
fn save_settings(backend: State<Backend>, settings: Settings) -> Out<()> {
    backend.call(|a| a.save_settings(settings))?
}

#[tauri::command(async)]
fn save_rules(backend: State<Backend>, set: String, rules: Vec<Rule>) -> Out<()> {
    backend.call(move |a| a.save_rules(&set, rules))?
}

#[tauri::command(async)]
fn save_profile(backend: State<Backend>, profile: Profile) -> Out<Profile> {
    backend.call(|a| a.save_profile(profile))?
}

#[tauri::command(async)]
fn profile_versions(backend: State<Backend>, id: String) -> Out<Vec<ProfileVersion>> {
    backend.call(move |a| a.profile_versions(&id))?
}

#[tauri::command(async)]
fn profile_preview(backend: State<Backend>, profile: Profile) -> Out<ProfilePreview> {
    backend.call(move |a| a.profile_preview(&profile))?
}

#[tauri::command(async, rename_all = "snake_case")]
fn profile_from_roast(backend: State<Backend>, roast_id: String) -> Out<Profile> {
    backend.call(move |a| a.profile_from_roast(&roast_id))?
}

#[tauri::command(async)]
fn roast_detail(backend: State<Backend>, id: String) -> Out<RoastDetail> {
    backend.call(move |a| a.roast_detail(&id))?
}

#[tauri::command(async, rename_all = "snake_case")]
fn update_roast(
    backend: State<Backend>,
    id: String,
    coffee: Option<String>,
    notes: Option<String>,
    tp_t: Option<f64>,
) -> Out<()> {
    backend.call(move |a| a.update_roast(&id, coffee, notes, tp_t))?
}

#[tauri::command(async, rename_all = "snake_case")]
fn preview_rules(backend: State<Backend>, rules: Vec<Rule>, reference_id: String) -> Out<Vec<PreviewResult>> {
    backend.call(move |a| a.preview_rules(rules, &reference_id))?
}

#[tauri::command(async)]
fn bluetooth_scan(app: tauri::AppHandle, on: bool) -> Out<()> {
    if on {
        caldera_bluetooth::prepare();
    }
    // Scanning itself has to run on the main thread.
    let (done, result) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = done.send(if on {
            caldera_bluetooth::start_scan()
        } else {
            caldera_bluetooth::stop_scan();
            Ok(())
        });
    })
    .map_err(|e| e.to_string())?;
    result.recv().map_err(|e| e.to_string())?
}

#[tauri::command(async)]
fn voices(speaker: State<speech::Speaker>) -> Vec<String> {
    speaker.voices()
}

#[tauri::command(async)]
fn speak(speaker: State<speech::Speaker>, text: String, voice: String, urgent: bool) {
    speaker.say(&text, &voice, urgent);
}

#[tauri::command]
fn bluetooth_devices() -> Vec<caldera_bluetooth::Device> {
    caldera_bluetooth::devices()
}

#[tauri::command(async)]
fn parse_quick(backend: State<Backend>, command: String) -> Out<Vec<Setting>> {
    backend.call(move |a| a.parse_quick(&command))
}

#[tauri::command(async)]
fn export_roast(backend: State<Backend>, id: String, kind: ExportKind, path: PathBuf) -> Out<()> {
    backend.call(move |a| a.export_roast(&id, kind, &path))?
}

/// The PDF is laid out by the window; this only writes it where the user chose.
#[tauri::command(async)]
fn write_pdf(path: PathBuf, bytes: Vec<u8>) -> Out<()> {
    if path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() != Some("pdf") {
        return Err("A PDF file name must end in .pdf".into());
    }
    std::fs::write(path, bytes).map_err(|e| format!("Could not write the PDF: {e}"))
}

#[tauri::command(async)]
fn export_all(backend: State<Backend>, path: PathBuf) -> Out<()> {
    backend.call(move |a| a.export_all(&path))?
}

#[tauri::command(async)]
fn set_data_dir(app: tauri::AppHandle, backend: State<Backend>, path: PathBuf) -> Out<()> {
    let dir = path.clone();
    backend.call(move |a| a.set_data_dir(&dir))??;
    let config = app.path().app_config_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&config)
        .and_then(|()| std::fs::write(config.join(DATA_DIR_POINTER), path.display().to_string()))
        .map_err(|e| format!("Could not remember the folder: {e}"))
}

#[tauri::command(async)]
fn open_data_dir(app: tauri::AppHandle, backend: State<Backend>) -> Out<()> {
    let dir = backend.call(|a| a.snapshot().library.data_dir)?;
    app.opener().open_path(dir, None::<&str>).map_err(|e| e.to_string())
}

fn data_dir(app: &tauri::AppHandle) -> Result<PathBuf, Box<dyn std::error::Error>> {
    if let Some(dir) = std::env::var_os("CALDERA_DATA_DIR") {
        return Ok(dir.into());
    }
    let pointer = app.path().app_config_dir()?.join(DATA_DIR_POINTER);
    if let Ok(dir) = std::fs::read_to_string(pointer) {
        if !dir.trim().is_empty() {
            return Ok(dir.trim().into());
        }
    }
    Ok(app.path().document_dir()?.join("CalderaOS"))
}

/// Development builds only: `CALDERA_SIM=1`, optionally with `CALDERA_SIM_SPEED=10`.
fn simulation() -> Option<f64> {
    if !cfg!(debug_assertions) || std::env::var_os("CALDERA_SIM").is_none() {
        return None;
    }
    Some(std::env::var("CALDERA_SIM_SPEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0))
}

/// Stops macOS from throttling a roast that is running in the background.
#[cfg(target_os = "macos")]
fn prevent_app_nap() {
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
    let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        &NSString::from_str("Recording a roast"),
    );
    // Held for as long as the app runs.
    std::mem::forget(activity);
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            #[cfg(target_os = "macos")]
            prevent_app_nap();
            let handle = app.handle().clone();
            let config = Config { data_dir: data_dir(&handle)?, simulate: simulation() };
            let backend = caldera_app::AppHandle::start(
                config,
                Box::new(move |event| {
                    let _ = handle.emit(EVENT, event);
                }),
            )?;
            app.manage(Backend(backend));
            app.manage(speech::Speaker::start());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            dispatch,
            save_settings,
            save_rules,
            save_profile,
            profile_versions,
            profile_preview,
            profile_from_roast,
            roast_detail,
            update_roast,
            preview_rules,
            bluetooth_scan,
            bluetooth_devices,
            voices,
            speak,
            parse_quick,
            export_roast,
            write_pdf,
            export_all,
            set_data_dir,
            open_data_dir,
        ])
        .build(tauri::generate_context!())
        .expect("could not start CalderaOS")
        .run(|app, event| {
            // Ends the machine session cleanly. A Bluetooth link is driven by this thread, so
            // it has to keep running while the session is told to stop.
            if let RunEvent::Exit = event {
                let app = app.clone();
                let stopping = std::thread::spawn(move || app.state::<Backend>().0.stop());
                let deadline = Instant::now() + Duration::from_secs(5);
                while !stopping.is_finished() && Instant::now() < deadline {
                    caldera_bluetooth::pump_main(Duration::from_millis(10));
                }
            }
        });
}
