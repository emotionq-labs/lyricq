//! LyricQ desktop editor (Tauri). The frontend in `ui/` is plain HTML/JS; alignment and file
//! output happen in `lyricq-core` through the commands below.
pub mod cli_install;
pub mod ops;
mod updates;

use lyricq_core::Timeline;
use ops::{AlignRequest, Capabilities, ExportRequest, Peaks, Progress};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};

/// Models stay loaded between runs; one alignment at a time.
#[derive(Default)]
struct AppState {
    engine: Arc<Mutex<ops::Engine>>,
}

#[derive(Serialize)]
struct Source {
    audio: PathBuf,
    lyrics: Option<PathBuf>,
    out_dir: PathBuf,
    stem: String,
}

#[tauri::command]
fn capabilities() -> Capabilities {
    ops::capabilities()
}

/// Classify a dropped or opened file and find its companion lyrics and output folder.
#[tauri::command]
fn source(audio: PathBuf) -> Result<Source, String> {
    if !ops::is_audio(&audio) {
        return Err(format!("{} is not a supported audio file", audio.display()));
    }
    Ok(Source {
        lyrics: ops::sibling_lyrics(&audio),
        out_dir: ops::default_out_dir(&audio),
        stem: ops::stem_of(&audio),
        audio,
    })
}

#[tauri::command]
fn kind(path: PathBuf) -> &'static str {
    if ops::is_audio(&path) {
        "audio"
    } else if ops::is_lyrics(&path) {
        "lyrics"
    } else if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
    {
        "timeline"
    } else {
        "other"
    }
}

#[tauri::command]
async fn peaks(path: PathBuf, buckets: usize) -> Result<Peaks, String> {
    tauri::async_runtime::spawn_blocking(move || ops::peaks(&path, buckets))
        .await
        .map_err(|e| e.to_string())?
}

/// Raw bytes (see [`ops::pcm`]), not JSON: a song is tens of megabytes.
#[tauri::command]
async fn pcm(path: PathBuf) -> Result<tauri::ipc::Response, String> {
    tauri::async_runtime::spawn_blocking(move || ops::pcm(&path))
        .await
        .map_err(|e| e.to_string())?
        .map(tauri::ipc::Response::new)
}

#[tauri::command]
async fn align(
    app: AppHandle,
    state: State<'_, AppState>,
    req: AlignRequest,
) -> Result<Timeline, String> {
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut engine = engine
            .try_lock()
            .map_err(|_| "an alignment is already running".to_string())?;
        let report: ops::Report = Arc::new(move |p: Progress| {
            let _ = app.emit("align://progress", p);
        });
        engine.align(&req, report)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The audio a timeline JSON was made from: the JSON's folder, then its parent (the CLI writes to
/// `lyrics/` next to the audio).
#[tauri::command]
fn locate_audio(json: PathBuf, file: String) -> Option<PathBuf> {
    let name = std::path::Path::new(&file).file_name()?;
    let dir = json.parent()?;
    [Some(dir), dir.parent()]
        .into_iter()
        .flatten()
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

#[tauri::command]
fn load_timeline(path: PathBuf) -> Result<Timeline, String> {
    ops::load_timeline(&path)
}

#[tauri::command]
fn save_timeline(path: PathBuf, timeline: Timeline) -> Result<(), String> {
    ops::save_timeline(&path, &timeline)
}

#[tauri::command]
fn export(req: ExportRequest) -> Result<Vec<PathBuf>, String> {
    ops::export(req)
}

/// What to do with the command line tool before reporting its status.
#[derive(serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum CliAction {
    Status,
    Install,
    /// Install over a `lyricq` the app did not put there (the user confirmed).
    Replace,
    Remove,
}

#[tauri::command]
async fn cli_tool(app: AppHandle, action: CliAction) -> Result<cli_install::Status, String> {
    let dirs = app.path();
    let err = |e: tauri::Error| e.to_string();
    let paths = cli_install::Paths::new(
        &dirs.home_dir().map_err(err)?,
        &dirs.local_data_dir().map_err(err)?,
        &dirs.app_data_dir().map_err(err)?,
    )?;
    tauri::async_runtime::spawn_blocking(move || {
        match action {
            CliAction::Status => {}
            CliAction::Install => cli_install::install(&paths, false)?,
            CliAction::Replace => cli_install::install(&paths, true)?,
            CliAction::Remove => cli_install::uninstall(&paths)?,
        }
        cli_install::status(&paths)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn update_check(app: AppHandle, look: bool) -> Result<updates::Status, String> {
    updates::check(app, look).await
}

#[tauri::command]
async fn update_download(app: AppHandle) -> Result<(), String> {
    updates::download(app).await
}

#[tauri::command]
async fn update_install(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // Restarting would throw a running alignment away.
        let _idle = engine
            .try_lock()
            .map_err(|_| "wait until the alignment has finished".to_string())?;
        updates::install(&app)
    })
    .await
    .map_err(|e| e.to_string())?
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(AppState::default())
        .manage(updates::Pending::default())
        .invoke_handler(tauri::generate_handler![
            capabilities,
            source,
            kind,
            peaks,
            pcm,
            align,
            locate_audio,
            load_timeline,
            save_timeline,
            export,
            cli_tool,
            update_check,
            update_download,
            update_install
        ])
        .run(tauri::generate_context!())
        .expect("error while running LyricQ");
}
