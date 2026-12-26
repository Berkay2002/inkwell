//! Claude through Anthropic's Agent SDK, the second choice in the Claude settings (docs/ai-claude.md): one small
//! program, `helper/claude/index.ts`, runs the user's own `claude` for every open document and hands on what it says.
//!
//! A `Chat` stands where a `Proc` stands: it takes and gives the same messages, so nothing else in this
//! folder knows which of the two is behind a conversation. The helper gets the environment a `claude` of
//! ours gets and lives in a Job object, and so does every `claude` it starts: all of it dies with Inkwell. Each of
//! those has a Job object of its own as well, so Inkwell can end one conversation without the helper's help.

use super::proc::{CLOSED, Proc};
use crate::ai::rpc::job::Job;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A helper that has not reported the end of a `claude` Inkwell ended by now hangs, and is ended itself.
const HANG: Duration = Duration::from_secs(3);

/// What a running conversation needs of its `claude`, ours or the helper's.
pub trait Child: Send + Sync {
    /// Queues one message. False when the child is gone.
    fn send(&self, msg: &Value) -> bool;
    fn is_alive(&self) -> bool;
    fn kill(&self);
    /// Last lines `claude` wrote to stderr.
    fn stderr_tail(&self) -> String;
    #[cfg(test)]
    fn pid(&self) -> u32;
}

impl Child for Proc {
    fn send(&self, msg: &Value) -> bool {
        self.send(msg)
    }
    fn is_alive(&self) -> bool {
        self.is_alive()
    }
    fn kill(&self) {
        self.kill()
    }
    fn stderr_tail(&self) -> String {
        self.stderr_tail()
    }
    #[cfg(test)]
    fn pid(&self) -> u32 {
        self.pid
    }
}

struct Line {
    tx: Mutex<Sender<Value>>,
    alive: AtomicBool,
    pid: AtomicU32,
    /// Holds this one `claude`, from the moment the helper names it.
    job: Job,
    killed: AtomicBool,
    stderr: Mutex<String>,
}

pub struct Helper {
    pub proc: Arc<Proc>,
    lines: Arc<Mutex<HashMap<String, Arc<Line>>>>,
    next: AtomicU64,
}

pub struct Chat {
    id: String,
    helper: Arc<Helper>,
    line: Arc<Line>,
}

impl Helper {
    pub fn start(program: &Path, env: &[(String, String)]) -> Result<Arc<Helper>, String> {
        let (proc, rx) = Proc::spawn(program, &[], env, &std::env::temp_dir())?;
        let lines: Arc<Mutex<HashMap<String, Arc<Line>>>> = Arc::default();
        let l = lines.clone();
        std::thread::Builder::new()
            .name("claude-helper".into())
            .spawn(move || {
                for v in rx {
                    if v.get("type").and_then(Value::as_str) == Some(CLOSED) {
                        for (_, line) in l.lock().unwrap().drain() {
                            line.take(v.clone());
                        }
                        return;
                    }
                    let id = v.get("chat").and_then(Value::as_str).unwrap_or_default();
                    let Some(line) = l.lock().unwrap().get(id).cloned() else { continue };
                    line.take(v["message"].clone());
                    if !line.alive.load(Ordering::SeqCst) {
                        l.lock().unwrap().remove(id);
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Arc::new(Helper { proc, lines, next: AtomicU64::new(0) }))
    }

    /// Starts a conversation with the fields in `start`; what comes back arrives on the receiver.
    pub fn open(self: &Arc<Self>, mut start: Value) -> Result<(Arc<Chat>, Receiver<Value>), String> {
        let id = self.next.fetch_add(1, Ordering::SeqCst).to_string();
        let (tx, rx) = mpsc::channel();
        let job = Job::new().ok_or("could not confine Claude Code to Inkwell's process group")?;
        let line = Arc::new(Line {
            tx: Mutex::new(tx),
            alive: AtomicBool::new(true),
            pid: AtomicU32::new(0),
            job,
            killed: AtomicBool::new(false),
            stderr: Mutex::default(),
        });
        self.lines.lock().unwrap().insert(id.clone(), line.clone());
        start["op"] = json!("start");
        start["chat"] = json!(id);
        // after the insert: a helper that ends just now either refuses this or closes the line
        if !self.proc.send(&start) {
            self.lines.lock().unwrap().remove(&id);
            return Err("Inkwell's Claude helper stopped. Ask again to restart it.".into());
        }
        Ok((Arc::new(Chat { id, helper: self.clone(), line }), rx))
    }
}

impl Line {
    fn take(&self, msg: Value) {
        let mut stderr = self.stderr.lock().unwrap();
        match msg.get("type").and_then(Value::as_str) {
            Some("__started__") => {
                let pid = msg["pid"].as_u64().unwrap_or(0) as u32;
                // one that is gone already cannot be adopted; the helper reports its end next
                self.job.adopt_pid(pid);
                self.pid.store(pid, Ordering::SeqCst);
                if self.killed.load(Ordering::SeqCst) {
                    self.job.terminate();
                }
                return;
            }
            Some("__stderr__") => {
                stderr.push_str(msg["text"].as_str().unwrap_or_default());
                let from = stderr.len().saturating_sub(8000);
                let from = (from..=stderr.len()).find(|i| stderr.is_char_boundary(*i)).unwrap_or(0);
                stderr.drain(..from);
                return;
            }
            Some(CLOSED) => {
                if stderr.trim().is_empty() {
                    stderr.push_str(msg.get("why").and_then(Value::as_str).unwrap_or_default());
                }
                self.alive.store(false, Ordering::SeqCst);
            }
            _ => {}
        }
        drop(stderr);
        let _ = self.tx.lock().unwrap().send(msg);
    }
}

impl Child for Chat {
    fn send(&self, msg: &Value) -> bool {
        self.is_alive() && self.helper.proc.send(&json!({ "op": "send", "chat": self.id, "message": msg }))
    }
    fn is_alive(&self) -> bool {
        self.line.alive.load(Ordering::SeqCst) && self.helper.proc.is_alive()
    }
    /// Ends this `claude` at once, whatever the helper is doing. The helper then has to report that end; one that
    /// does not is ended too, and the other conversations start again with their next question.
    fn kill(&self) {
        if self.line.killed.swap(true, Ordering::SeqCst) {
            return;
        }
        self.line.job.terminate();
        self.helper.proc.send(&json!({ "op": "close", "chat": self.id }));
        let (helper, line) = (self.helper.clone(), self.line.clone());
        std::thread::spawn(move || {
            let end = Instant::now() + HANG;
            while line.alive.load(Ordering::SeqCst) {
                if Instant::now() > end {
                    return helper.proc.kill();
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
    }
    fn stderr_tail(&self) -> String {
        self.line.stderr.lock().unwrap().clone()
    }
    #[cfg(test)]
    fn pid(&self) -> u32 {
        self.line.pid.load(Ordering::SeqCst)
    }
}
