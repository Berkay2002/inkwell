//! The window's side of `connect`: the commands, the events, and the bridge's start. Only the main window
//! exists, and only it may answer for the user.

use super::{Connect, Event, Level, StateDto, bridge::Bridge};
use crate::ai::{ActingHost, Hub};
use crate::engine::{DocId, Engine};
use crate::convert::docx::Zip;
use crate::paths::Paths;
use crate::recents;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};

type Other<'a> = State<'a, Arc<Connect>>;

/// Called once at startup: listens if the user left the switch on.
pub fn start(app: &AppHandle) -> Result<(), String> {
    let eng = app.state::<Arc<Engine>>().inner().clone();
    let (dir, _) = recents::data_dir(app)?;
    let (for_host, for_events, e) = (app.clone(), app.clone(), eng.clone());
    let c = Connect::new(
        eng,
        app.state::<Arc<Hub>>().inner().clone(),
        dir,
        Box::new(move |doc, who| Arc::new(ActingHost::new(e.clone(), doc, for_host.clone(), "main".into(), who))),
        Arc::new(move |event| {
            let _ = match event {
                Event::Changed => for_events.emit("connect-changed", ()),
                Event::Call { app, name, doc, event } => {
                    for_events.emit("connect-call", json!({ "app": app, "name": name, "doc": doc, "event": event }))
                }
            };
        }),
    );
    app.manage(c.clone());
    c.restore();
    Ok(())
}

/// `inkwell.exe --mcp`: serves stdin and stdout until the client closes them.
pub fn run_bridge() {
    let dir = std::env::var_os("INKWELL_DATA_DIR").filter(|d| !d.is_empty()).map(PathBuf::from);
    // the same folder as `recents::data_dir`, without starting the app to ask
    let Some(dir) = dir.or_else(|| dirs::data_dir().map(|d| d.join(IDENTIFIER))) else { return };
    Bridge::new(dir).serve(std::io::stdin().lock(), std::io::stdout());
}

/// `identifier` of tauri.conf.json (a test keeps them the same).
pub(super) const IDENTIFIER: &str = "app.inkwell.desktop";

async fn off_thread<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> Result<R, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn connect_state(c: Other<'_>) -> StateDto {
    c.state()
}

#[tauri::command]
pub async fn connect_enable(c: Other<'_>, on: bool) -> Result<(), String> {
    let c = c.inner().clone();
    off_thread(move || c.set_enabled(on)).await?
}

/// The consent question's answer: `doc` is the document the user saw named; no `level` is a no.
#[tauri::command]
pub fn connect_answer(c: Other<'_>, app: u64, ask: u64, doc: Option<DocId>, level: Option<Level>) {
    c.answer(app, ask, doc, level);
}

/// Apply or Reject on the card of one call.
#[tauri::command]
pub fn connect_decide(c: Other<'_>, app: u64, call: String, allow: bool) {
    c.decide(app, &call, allow);
}

#[tauri::command]
pub fn connect_level(c: Other<'_>, app: u64, level: Level) {
    c.set_level(app, level);
}

/// Disconnect.
#[tauri::command]
pub fn connect_end(c: Other<'_>, app: u64) {
    c.end(app);
}

/// The document in front and its page (0-based), for "the PDF I have open" and "this page".
#[tauri::command]
pub fn connect_view(c: Other<'_>, doc: Option<DocId>, page: u32) {
    c.set_view(doc.map(|d| (d, page)));
}

fn this_exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("Inkwell could not find its own program file: {e}"))
}

/// The program the other app has to start, for the settings page to show in each app's own words.
#[tauri::command]
pub fn connect_exe() -> Result<String, String> {
    Ok(this_exe()?.to_string_lossy().into_owned())
}

/// Writes the extension Claude Desktop installs to the file the user picked (`pick_save`).
#[tauri::command]
pub async fn connect_save_extension(window: tauri::Window, reg: State<'_, Paths>, to: String) -> Result<(), String> {
    let dest = reg.take_save(window.label(), &to).map_err(|e| e.to_string())?;
    off_thread(move || {
        std::fs::write(&dest, extension(&this_exe()?)).map_err(|e| format!("The extension could not be saved: {e}"))
    })
    .await?
}

/// Claude Desktop's extension format (`.mcpb`: a zip with a manifest). It only points at this Inkwell, so it stays
/// small and never holds an old copy of the program.
pub(super) fn extension(exe: &Path) -> Vec<u8> {
    let exe = exe.to_string_lossy();
    let manifest = json!({
        "manifest_version": "0.3",
        "name": "inkwell",
        "display_name": "Inkwell",
        "version": env!("CARGO_PKG_VERSION"),
        "description": "Work in the PDF you have open in Inkwell: read, search, comment, redact and organise pages.",
        "long_description": "Inkwell asks you before Claude may read a document, and again before every change. Nothing is \
                             saved unless you save it. Turn it on in Inkwell first: Home, the gear, Use Inkwell from other apps.",
        "author": { "name": "Inkwell" },
        "homepage": "https://github.com/Berkay2002/inkwell",
        "icon": "icon.png",
        "server": {
            "type": "binary",
            "entry_point": "README.txt",
            "mcp_config": { "command": exe, "args": ["--mcp"] },
        },
        "tools_generated": true,
        "compatibility": { "platforms": ["win32"] },
    });
    let readme = format!(
        "This extension starts the Inkwell on this computer:\r\n{exe}\r\n\r\nIf you move Inkwell, save a new extension from Inkwell and install that.\r\n"
    );
    let mut z = Zip::default();
    z.add("manifest.json", &serde_json::to_vec_pretty(&manifest).unwrap_or_default(), true);
    z.add("README.txt", readme.as_bytes(), true);
    z.add("icon.png", include_bytes!("../../../icons/icon.png"), false);
    z.finish()
}
