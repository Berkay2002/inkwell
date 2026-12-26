//! `inkwell.exe --mcp`: what Claude Desktop, Claude Code or Codex starts to reach the Inkwell that is
//! already open. It speaks MCP on stdin/stdout and passes tool calls on to the running app over
//! 127.0.0.1. No window, no engine, no document: it holds nothing but the app's address.
//!
//! `initialize` and `tools/list` are answered here, so a client always gets its tool list. A call
//! that cannot reach Inkwell is answered with a sentence saying why, and never waits for ever. It does
//! not start Inkwell.

use super::{ENDPOINT, local_reply, read_enabled, refusal};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const CONNECT: Duration = Duration::from_secs(2);
/// Hello and attach answer at once; whatever else sits on a stale port gets no longer than this.
const HELLO: Duration = Duration::from_secs(5);
/// Inkwell answers a call within `super::ANSWER` (45 s), whatever the user does.
const CALL: Duration = Duration::from_secs(75);
/// More than any tool result (a page picture is about a megabyte).
const MAX_REPLY: u64 = 64 << 20;

pub(super) const OFF: &str = "Use from other apps is turned off in Inkwell's settings. Tell the user: they can turn it on in \
                   Inkwell: Home, the gear, Use Inkwell from other apps.";
pub(super) const NOT_OPEN: &str = "Inkwell is not running. Tell the user: open the document in Inkwell first.";
const ENDED: &str = "The user disconnected this app in Inkwell, so it cannot reach their documents any more. Do not try \
                     again; tell the user they can restart this app (or start a new session) to connect again.";
const LOST: &str = "Inkwell closed the connection before it answered. If this was a change, it may or may not have been made: \
                    read the document again before you repeat it.";

pub struct Bridge {
    dir: PathBuf,
    /// The client's own `initialize` params, repeated to every Inkwell this process connects to.
    hello: Mutex<Value>,
    link: Mutex<Option<Link>>,
    /// The user pressed Disconnect: this process does not come back by itself.
    ended: Arc<AtomicBool>,
}

#[derive(Clone)]
struct Link {
    port: u16,
    token: String,
    session: String,
    alive: Arc<AtomicBool>,
    /// Open for as long as this app is connected.
    stream: Arc<TcpStream>,
}

/// Why a request got no answer: `Unsent` never reached Inkwell's tools, so it may be sent again.
enum Fail {
    Unsent,
    Lost,
}

impl Bridge {
    pub fn new(dir: PathBuf) -> Arc<Self> {
        Arc::new(Self { dir, hello: Mutex::new(json!({})), link: Mutex::new(None), ended: Arc::default() })
    }

    /// Serves until the client closes its end.
    pub fn serve(self: Arc<Self>, input: impl BufRead, out: impl Write + Send + 'static) {
        let out = Arc::new(Mutex::new(out));
        for line in input.split(b'\n').map_while(Result::ok) {
            if line.trim_ascii().is_empty() {
                continue;
            }
            let say = |v: &Value| write_line(&out, v);
            let Ok(msg) = serde_json::from_slice::<Value>(&line) else {
                say(&json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "not JSON" } }));
                continue;
            };
            if msg["method"] == "initialize" {
                *self.hello.lock().unwrap() = msg["params"].clone();
                let me = self.clone();
                // shows the app in Inkwell from the start; a call connects by itself if this comes to nothing
                std::thread::spawn(move || drop(me.link()));
            }
            if msg["method"] == "tools/call" && msg.get("id").is_some() {
                // on its own thread: a call may wait for the user while others are answered
                let (me, out) = (self.clone(), out.clone());
                std::thread::spawn(move || write_line(&out, &me.call(&msg)));
            } else if let Some(reply) = local_reply(&msg) {
                say(&reply);
            }
        }
        // the client is gone, and Inkwell sees it at once
        if let Some(l) = self.link.lock().unwrap().take() {
            let _ = l.stream.shutdown(Shutdown::Both);
        }
    }

    fn call(&self, msg: &Value) -> Value {
        let result = self.forward(msg).unwrap_or_else(|why| refusal(&why));
        json!({ "jsonrpc": "2.0", "id": msg["id"], "result": result })
    }

    fn forward(&self, msg: &Value) -> Result<Value, String> {
        for _ in 0..2 {
            let link = self.link()?;
            match post(&link, msg, CALL) {
                Ok(v) => return v.get("result").cloned().ok_or_else(|| "Inkwell could not read that call.".to_string()),
                // Inkwell was closed or restarted since: look for it once more
                Err(Fail::Unsent) => *self.link.lock().unwrap() = None,
                Err(Fail::Lost) if self.ended.load(Ordering::SeqCst) => return Err(ENDED.into()),
                Err(Fail::Lost) if !read_enabled(&self.dir) => return Err(OFF.into()),
                Err(Fail::Lost) => return Err(LOST.into()),
            }
        }
        Err(NOT_OPEN.into())
    }

    /// The running Inkwell, connected to on first use and again after it was closed.
    fn link(&self) -> Result<Link, String> {
        let mut held = self.link.lock().unwrap();
        if self.ended.load(Ordering::SeqCst) {
            return Err(ENDED.into());
        }
        if let Some(l) = held.as_ref().filter(|l| l.alive.load(Ordering::SeqCst)) {
            return Ok(l.clone());
        }
        *held = None;
        if !read_enabled(&self.dir) {
            return Err(OFF.into());
        }
        let link = self.connect().ok_or(NOT_OPEN)?;
        *held = Some(link.clone());
        Ok(link)
    }

    fn connect(&self) -> Option<Link> {
        let at: Value = serde_json::from_slice(&std::fs::read(self.dir.join(ENDPOINT)).ok()?).ok()?;
        // left by a crash: whoever has that port now is not Inkwell
        if at["pid"].as_u64().is_some_and(|p| !running(p as u32)) {
            return None;
        }
        let port = u16::try_from(at["port"].as_u64()?).ok()?;
        let token = at["token"].as_str()?.to_string();
        let hello = json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": *self.hello.lock().unwrap() });
        let mut r = send(port, &token, None, "POST", Some(&hello), HELLO).ok()?;
        let session = r.session.take()?;
        // the open stream is what makes this a connection: Inkwell shows it while it lasts and either side ends it
        let mut stream = send(port, &token, Some(&session), "GET", None, HELLO).ok()?;
        let conn = stream.body.get_ref().get_ref();
        conn.set_read_timeout(None).ok()?;
        let conn = Arc::new(conn.try_clone().ok()?);
        let alive = Arc::new(AtomicBool::new(true));
        let (up, ended) = (alive.clone(), self.ended.clone());
        std::thread::spawn(move || {
            let mut line = String::new();
            while stream.body.read_line(&mut line).is_ok_and(|n| n > 0) {
                if line.trim_end() == "event: ended" {
                    ended.store(true, Ordering::SeqCst);
                }
                line.clear();
            }
            up.store(false, Ordering::SeqCst);
            // Inkwell let go: so does this side
            let _ = stream.body.get_ref().get_ref().shutdown(Shutdown::Both);
        });
        Some(Link { port, token, session, alive, stream: conn })
    }
}

/// False only when there surely is no such process.
#[cfg(windows)]
fn running(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, GetLastError};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: the handle is only checked and closed.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return GetLastError() != ERROR_INVALID_PARAMETER;
        }
        CloseHandle(h);
        true
    }
}

#[cfg(not(windows))]
fn running(_: u32) -> bool {
    true
}

fn write_line(out: &Mutex<impl Write>, v: &Value) {
    let mut line = v.to_string();
    line.push('\n');
    let mut out = out.lock().unwrap();
    // a client that has gone is noticed on stdin
    let _ = out.write_all(line.as_bytes()).and_then(|()| out.flush());
}

struct Response {
    session: Option<String>,
    body: BufReader<std::io::Take<TcpStream>>,
}

fn post(link: &Link, msg: &Value, wait: Duration) -> Result<Value, Fail> {
    let mut r = send(link.port, &link.token, Some(&link.session), "POST", Some(msg), wait)?;
    let mut body = Vec::new();
    r.body.read_to_end(&mut body).map_err(|_| Fail::Lost)?;
    serde_json::from_slice(&body).map_err(|_| Fail::Lost)
}

fn send(port: u16, token: &str, session: Option<&str>, method: &str, msg: Option<&Value>, wait: Duration) -> Result<Response, Fail> {
    let mut conn = TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), CONNECT).map_err(|_| Fail::Unsent)?;
    let _ = conn.set_read_timeout(Some(wait));
    let _ = conn.set_write_timeout(Some(HELLO));
    let body = msg.map(Value::to_string).unwrap_or_default();
    let session = session.map(|s| format!("Mcp-Session-Id: {s}\r\n")).unwrap_or_default();
    let head = format!(
        "{method} /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\n{session}\
         Accept: application/json, text/event-stream\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    conn.write_all(head.as_bytes()).and_then(|()| conn.write_all(body.as_bytes())).map_err(|_| Fail::Lost)?;
    let mut r = BufReader::new(conn.take(MAX_REPLY));
    let mut line = String::new();
    r.read_line(&mut line).map_err(|_| Fail::Lost)?;
    let status = line.split_whitespace().nth(1).unwrap_or_default().to_string();
    let mut session = None;
    loop {
        line.clear();
        if r.read_line(&mut line).map_err(|_| Fail::Lost)? == 0 {
            return Err(Fail::Lost);
        }
        let h = line.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            if k.eq_ignore_ascii_case("mcp-session-id") {
                session = Some(v.trim().to_string());
            }
        }
    }
    match status.as_str() {
        "200" => Ok(Response { session, body: r }),
        // another Inkwell on that port, or one that no longer knows this session: refused before any tool ran
        "401" | "403" | "404" => Err(Fail::Unsent),
        _ => Err(Fail::Lost),
    }
}
