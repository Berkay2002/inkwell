//! The AI assistant: chat, summaries and cited answers about an open document, powered by the
//! user's own subscription through the locally logged-in CLI of their choice: Codex (ChatGPT,
//! `codex app-server`) or Claude Code (`claude`, see `claude/`). An API key for Claude is used only when the
//! user chose that; it is kept by Windows. Inkwell itself keeps only the Claude settings (`claude.json`);
//! Claude Code keeps its usual local session transcripts of a chat, as it does for any run. Text leaves the machine only on an explicit user
//! action. `connect/` is the other direction: the user's own AI apps working in the open document.

pub mod actions;
pub mod chat;
pub mod claude;
pub mod codex;
pub mod connect;
pub mod jobs;
mod gate;
pub mod provider;
pub mod rpc;
pub mod text;
pub mod toolbox;
pub mod tools;

use crate::engine::edit::EditSource;
use crate::engine::{DocId, Engine, OutlineItem, pool::class};
pub use chat::Assistant;
use chat::{AskRequest, ChatEvent, Prepared, Status};
pub use provider::{Hub, Provider, ProviderId};
use claude::{Choice, ClaudeProvider, RunsOnName};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State, Window};
use tauri_plugin_dialog::DialogExt;
use text::DocText;

/// The engine side of one open document, for the tools. A tab that closed meanwhile makes every
/// call fail with "document closed", which the model reads.
struct EngineHost {
    eng: Arc<Engine>,
    doc: DocId,
}

impl tools::DocHost for EngineHost {
    fn meta(&self) -> Vec<(&'static str, String)> {
        let doc = self.doc;
        self.eng.call(class::BACKGROUND, move |e| e.metadata(doc)).unwrap_or_default()
    }

    fn outline(&self) -> Result<Vec<OutlineItem>, String> {
        let doc = self.doc;
        self.eng.call(class::INTERACTIVE, move |e| e.outline(doc)).map_err(|e| e.to_string())
    }

    fn page_png(&self, rev: u32, page: u32, max_px: u32) -> Result<Vec<u8>, String> {
        let doc = self.doc;
        self.eng.call(class::INTERACTIVE, move |e| e.page_png(doc, rev, page, max_px)).map_err(|e| e.to_string())
    }
}

/// The host of one turn: the engine side plus the edit lane the action tools change the document
/// through. Every change of the turn is made as `EditSource::Assistant { turn }`, so the whole turn
/// is one undo unit; once one landed, page images are rendered from the document as it is now.
struct ActingHost {
    inner: EngineHost,
    turn: String,
    edited: AtomicBool,
    /// The window the question came from: files the assistant makes are offered to it as open tokens.
    app: tauri::AppHandle,
    window: String,
}

impl ActingHost {
    /// `who` names the maker in the undo and version history: "assistant", or the app a call came from.
    fn new(eng: Arc<Engine>, doc: DocId, app: tauri::AppHandle, window: String, who: &str) -> Self {
        static TURNS: AtomicU64 = AtomicU64::new(1);
        let n = TURNS.fetch_add(1, Ordering::Relaxed);
        ActingHost { inner: EngineHost { eng, doc }, turn: format!("{who}-{n}"), edited: AtomicBool::new(false), app, window }
    }
}

impl tools::DocHost for ActingHost {
    fn meta(&self) -> Vec<(&'static str, String)> {
        self.inner.meta()
    }

    fn outline(&self) -> Result<Vec<OutlineItem>, String> {
        self.inner.outline()
    }

    fn page_png(&self, rev: u32, page: u32, max_px: u32) -> Result<Vec<u8>, String> {
        let rev = if self.edited.load(Ordering::SeqCst) {
            self.inner.eng.doc_entry(self.inner.doc).map_err(|e| e.to_string())?.generation()
        } else {
            rev
        };
        self.inner.page_png(rev, page, max_px)
    }

    fn lane(&self) -> Option<tools::Lane<'_>> {
        Some(tools::Lane {
            eng: &self.inner.eng,
            doc: self.inner.doc,
            source: EditSource::Assistant { turn: self.turn.clone() },
            edited: &self.edited,
        })
    }

    fn offer_file(&self, path: &str) -> Option<String> {
        let paths = self.app.try_state::<crate::paths::Paths>()?;
        Some(paths.issue_open(&self.window, path.to_string()).token)
    }

    fn tesseract(&self) -> Option<std::path::PathBuf> {
        self.app.try_state::<Arc<crate::tools::paths::ToolPaths>>()?.tesseract()
    }
}

type Ai<'a> = State<'a, Arc<Hub>>;
type Eng<'a> = State<'a, Arc<Engine>>;

fn text_for(eng: &Arc<Engine>, hub: &Hub, doc: DocId) -> Result<Arc<DocText>, String> {
    let rev = eng.doc_entry(doc).map_err(|e| e.to_string())?.generation();
    hub.doc_text(doc, rev, || text::extract(eng, doc).map_err(|e| e.to_string()))
}

async fn off_thread<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> Result<R, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())
}

/// Installed / signed in / models of the chosen provider (Codex when none is named). Starts its CLI
/// if it is not running yet.
#[tauri::command]
pub async fn ai_status(ai: Ai<'_>, provider: Option<ProviderId>) -> Result<Status, String> {
    let p = ai.provider(provider.unwrap_or_default());
    off_thread(move || p.status()).await
}

/// Reads the document's text (cached) and warms its chat, so the first question is quick.
#[tauri::command]
pub async fn ai_prepare(eng: Eng<'_>, ai: Ai<'_>, doc: DocId, provider: Option<ProviderId>) -> Result<Prepared, String> {
    let (eng, ai) = (eng.inner().clone(), ai.inner().clone());
    off_thread(move || {
        let t = text_for(&eng, &ai, doc)?;
        let out = Prepared { pages: t.pages, chars: t.chars, enough: t.enough() };
        if out.enough {
            let (p, rev) = (ai.provider(provider.unwrap_or_default()), t.rev);
            std::thread::spawn(move || p.warm(doc, rev));
        }
        Ok(out)
    })
    .await?
}

/// Starts a question; the answer streams through `on_event`. Returns once the turn is queued.
#[tauri::command]
pub fn ai_ask(
    window: tauri::Window,
    eng: Eng<'_>,
    ai: Ai<'_>,
    doc: DocId,
    req: AskRequest,
    provider: Option<ProviderId>,
    on_event: Channel<ChatEvent>,
) -> Result<(), String> {
    let (eng, ai) = (eng.inner().clone(), ai.inner().clone());
    let host = Arc::new(ActingHost::new(eng.clone(), doc, window.app_handle().clone(), window.label().to_string(), "assistant"));
    let p = ai.provider(provider.unwrap_or_default());
    let loader: provider::Loader = {
        let ai = ai.clone();
        Box::new(move || text_for(&eng, &ai, doc))
    };
    p.ask(
        doc,
        req,
        loader,
        host,
        Arc::new(move |e| {
            let _ = on_event.send(e);
        }),
    )
}

#[tauri::command]
pub fn ai_cancel(ai: Ai<'_>, doc: DocId) {
    ai.cancel(doc);
}

/// Apply (`allow`) or Reject of the change card the assistant is waiting on.
#[tauri::command]
pub fn ai_tool_decision(ai: Ai<'_>, doc: DocId, call_id: String, allow: bool) {
    ai.decide(doc, &call_id, allow);
}

/// The user changed the permission mode while a turn runs: the very next tool call obeys it.
#[tauri::command]
pub fn ai_set_permissions(ai: Ai<'_>, doc: DocId, mode: tools::Mode) {
    ai.set_permissions(doc, mode);
}

const CLAUDE_FILE: &str = "claude.json";

/// The Claude settings (`claude.json`).
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ClaudeSetup {
    /// The `claude` the user picked.
    path: Option<PathBuf>,
    /// Through the Agent SDK's helper instead of directly.
    sdk: bool,
    /// What it runs on, without the key.
    #[serde(flatten)]
    choice: Choice,
}

/// The settings as the window shows them: also which keys are kept, never a key.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeSetupDto {
    #[serde(flatten)]
    setup: ClaudeSetup,
    has_key: bool,
    has_endpoint_key: bool,
}

impl ClaudeSetup {
    fn of(claude: &ClaudeProvider) -> Self {
        Self { path: claude.executable(), sdk: claude.uses_sdk(), choice: claude.choice() }
    }
}

fn claude_file(app: &AppHandle) -> Option<PathBuf> {
    // a scratch run keeps its own, as it does the recent files
    let scratch = std::env::var_os("INKWELL_DATA_DIR").filter(|d| !d.is_empty()).map(PathBuf::from);
    scratch.or_else(|| app.path().app_config_dir().ok()).map(|d| d.join(CLAUDE_FILE))
}

fn save_claude(app: &AppHandle, hub: &Hub) -> Result<(), String> {
    let file = claude_file(app).ok_or("The settings folder was not found.")?;
    let tmp = file.with_extension("json.tmp");
    let body = serde_json::to_vec(&ClaudeSetup::of(hub.claude())).map_err(|e| e.to_string())?;
    file.parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&tmp, body))
        .and_then(|()| std::fs::rename(&tmp, &file))
        .map_err(|e| format!("The setting could not be saved: {e}"))
}

/// Picks up the choices of an earlier run (called once at startup). The picked file is vetted again, not started;
/// one that is gone or no longer qualifies is dropped.
pub fn restore_claude(app: &AppHandle, hub: &Hub) {
    let saved = claude_file(app).and_then(|f| std::fs::read(f).ok());
    let Some(s) = saved.and_then(|b| serde_json::from_slice::<ClaudeSetup>(&b).ok()) else { return };
    hub.claude().use_sdk(s.sdk);
    let _ = hub.claude().choose(s.choice);
    if s.path.is_some_and(|p| !hub.claude().restore_executable(&p)) {
        let _ = save_claude(app, hub);
    }
}

#[tauri::command]
pub fn ai_claude_setup(ai: Ai<'_>) -> ClaudeSetupDto {
    let c = ai.claude();
    ClaudeSetupDto { setup: ClaudeSetup::of(c), has_key: c.has_key(RunsOnName::Key), has_endpoint_key: c.has_key(RunsOnName::Endpoint) }
}

/// What Claude runs on, among the choices that are already set up.
#[tauri::command]
pub fn ai_claude_run_on(app: AppHandle, ai: Ai<'_>, runs_on: RunsOnName) -> Result<(), String> {
    ai.claude().choose(Choice { runs_on, ..ai.claude().choice() })?;
    save_claude(&app, &ai)
}

/// Keeps the pasted API key in the Windows Credential Manager and runs on it.
#[tauri::command]
pub fn ai_claude_use_key(app: AppHandle, ai: Ai<'_>, key: String) -> Result<(), String> {
    ai.claude().use_key(key)?;
    save_claude(&app, &ai)
}

/// Runs on another endpoint; without `key`, with the one kept for that same address.
#[tauri::command]
pub fn ai_claude_use_endpoint(app: AppHandle, ai: Ai<'_>, address: String, token: bool, key: Option<String>) -> Result<(), String> {
    ai.claude().use_endpoint(&address, token, key)?;
    save_claude(&app, &ai)
}

#[tauri::command]
pub fn ai_claude_remove_key(ai: Ai<'_>, of: RunsOnName) -> Result<(), String> {
    ai.claude().remove_key(of)
}

/// Claude Code directly, or through the Claude Agent SDK. An open chat goes on from its next question.
#[tauri::command]
pub fn ai_claude_use_sdk(app: AppHandle, ai: Ai<'_>, on: bool) -> Result<(), String> {
    ai.claude().use_sdk(on);
    save_claude(&app, &ai)
}

/// Shows the file dialog for `claude`. A file that is not Claude Code is an error with a message;
/// closing the dialog is `None`. The webview never supplies a path: the choice is made, checked and
/// kept here.
#[tauri::command]
pub async fn ai_pick_claude_path(app: AppHandle, window: Window, ai: Ai<'_>) -> Result<Option<String>, String> {
    let ai = ai.inner().clone();
    off_thread(move || -> Result<Option<String>, String> {
        let mut d = window.dialog().file().set_parent(&window).set_title("Choose the Claude Code program");
        if cfg!(windows) {
            d = d.add_filter("Claude Code", &["exe", "cmd"]);
        }
        let Some(picked) = d.blocking_pick_file().and_then(|f| f.into_path().ok()) else {
            return Ok(None);
        };
        let chosen = ai.claude().choose_executable(&picked)?;
        save_claude(&app, &ai)?;
        Ok(Some(chosen.to_string_lossy().into_owned()))
    })
    .await?
}

/// Forgets the chosen file: Inkwell looks for `claude` itself again.
#[tauri::command]
pub fn ai_clear_claude_path(app: AppHandle, ai: Ai<'_>) -> Result<(), String> {
    ai.claude().clear_executable();
    save_claude(&app, &ai)
}

/// The document was closed: drop its chats and cached text.
#[tauri::command]
pub async fn ai_close(ai: Ai<'_>, doc: DocId) -> Result<(), String> {
    let ai = ai.inner().clone();
    off_thread(move || ai.close_doc(doc)).await
}

#[cfg(test)]
mod claude_file_tests {
    use super::*;

    #[test]
    fn a_file_from_before_the_choices_still_loads_and_runs_on_the_subscription() {
        let old: ClaudeSetup = serde_json::from_str(r#"{"path":"C:\\tools\\claude.exe"}"#).unwrap();
        assert_eq!((old.path, old.sdk, old.choice), (Some("C:\\tools\\claude.exe".into()), false, Choice::default()));
        let new = r#"{"path":null,"sdk":true,"runsOn":"endpoint","endpoint":{"address":"https://e.example","token":true}}"#;
        assert_eq!(serde_json::to_string(&serde_json::from_str::<ClaudeSetup>(new).unwrap()).unwrap(), new);
    }
}
