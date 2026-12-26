//! Inkwell's tools as an MCP server (streamable HTTP, JSON responses), for one `claude` child or for the
//! user's other AI apps (`ai/connect/`, which brings its own `Service`).
//!
//! Bound to 127.0.0.1 on a port the OS picks, for the life of that child (or of that switch) only. Every
//! request must carry the bearer token generated for this server (it travels in a private
//! file, never on a command line), a `Host` naming this very address and no `Origin` header (a web
//! page cannot call it). A request failing any of that gets an answer without a tool being touched.
//!
//! The tool handler runs on the request's own thread: it may wait for the user (an approval card)
//! for minutes, and other requests keep being served meanwhile.

use crate::ai::tools::{self, Tool};
use base64::Engine as _;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// What the handler gets: tool name, arguments, and the id the model gave the call (Claude Code puts
/// it in `_meta`), which the activity trail and the approval card use.
pub type Handler = Arc<dyn Fn(&str, Value, Option<String>) -> Result<tools::Output, String> + Send + Sync>;

/// What the server answers with, once a request is allowed in.
pub trait Service: Send + Sync + 'static {
    /// One JSON-RPC message; `session` is its `Mcp-Session-Id`.
    fn message(&self, session: Option<&str>, msg: &Value) -> Reply;
    /// A GET: keeps the connection for as long as it needs it, or hands it back (405).
    fn stream(&self, _session: Option<&str>, conn: TcpStream) -> Result<(), TcpStream> {
        Err(conn)
    }
}

pub enum Reply {
    /// `None`: a notification, nothing to answer.
    Body(Option<Value>),
    /// The answer to `initialize`, with the session it started.
    Hello { body: Value, session: String },
    /// No such session (404).
    Unknown,
}

/// The tools for one `claude` child, which has the only session there is.
struct Tools {
    tools: Arc<RwLock<Vec<Arc<Tool>>>>,
    handler: Handler,
}

impl Service for Tools {
    fn message(&self, _: Option<&str>, msg: &Value) -> Reply {
        Reply::Body(rpc(msg, &self.tools, &self.handler))
    }
}

const MAX_HEADER: usize = 16 * 1024;
const MAX_BODY: usize = 2 * 1024 * 1024;
/// A request that is not all here in this time is dropped (a connection that never speaks, or a byte at a time).
const READ_TIMEOUT: Duration = Duration::from_secs(10);
/// So is a client that does not take its answer.
const WRITE_TIMEOUT: Duration = Duration::from_secs(15);
/// Connections served at once; more are dropped unanswered.
const MAX_CONNECTIONS: usize = 128;

pub struct McpServer {
    pub port: u16,
    pub token: String,
    stop: Arc<AtomicBool>,
    accepting: Mutex<Option<JoinHandle<()>>>,
}

impl McpServer {
    pub fn start(tools: Arc<RwLock<Vec<Arc<Tool>>>>, handler: Handler) -> std::io::Result<McpServer> {
        Self::serve(Arc::new(Tools { tools, handler }))
    }

    pub fn serve(service: Arc<dyn Service>) -> std::io::Result<McpServer> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let token = random_token();
        let stop = Arc::new(AtomicBool::new(false));
        let st = stop.clone();
        let tok = token.clone();
        let open = Arc::new(AtomicUsize::new(0));
        let accepting = std::thread::Builder::new().name("mcp".into()).spawn(move || {
            while !st.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((conn, _)) => {
                        if open.load(Ordering::SeqCst) >= MAX_CONNECTIONS {
                            continue;
                        }
                        let one = Counted::new(&open);
                        let (service, tok, st) = (service.clone(), tok.clone(), st.clone());
                        let _ = std::thread::Builder::new().name("mcp-conn".into()).spawn(move || {
                            let _one = one;
                            serve(conn, port, &tok, &st, &*service)
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(40)),
                    Err(_) => std::thread::sleep(Duration::from_millis(200)),
                }
            }
        })?;
        Ok(McpServer { port, token, stop, accepting: Mutex::new(Some(accepting)) })
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/mcp", self.port)
    }

    /// Stops accepting. Calls already running finish (the turn's cancel flag ends their waits).
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// [`McpServer::stop`], and the port is closed when it returns.
    pub fn close(&self) {
        self.stop();
        if let Some(t) = self.accepting.lock().unwrap().take() {
            let _ = t.join();
        }
    }
}

/// One served connection, counted while it lives.
struct Counted(Arc<AtomicUsize>);

impl Counted {
    fn new(n: &Arc<AtomicUsize>) -> Self {
        n.fetch_add(1, Ordering::SeqCst);
        Counted(n.clone())
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Drop for McpServer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// 256 bits from the OS, hex.
fn random_token() -> String {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).expect("the OS random source");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn same(a: &str, b: &str) -> bool {
    // constant time over the length of the shorter; the length itself is not secret
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

/// The connection, read until one moment for the whole request.
struct Within {
    conn: TcpStream,
    until: Instant,
}

impl Read for Within {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        let left = self.until.saturating_duration_since(Instant::now());
        // a zero timeout would mean none
        self.conn.set_read_timeout(Some(left.max(Duration::from_millis(1))))?;
        self.conn.read(b)
    }
}

fn read_request(conn: &TcpStream) -> Result<Request, (u16, &'static str)> {
    // a line that never ends must not fill the memory: the limit is lifted to the body's once its length is known
    let conn = Within { conn: conn.try_clone().map_err(|_| (500, "io"))?, until: Instant::now() + READ_TIMEOUT };
    let mut r = BufReader::new(conn.take(MAX_HEADER as u64));
    let mut line = String::new();
    r.read_line(&mut line).map_err(|_| (400, "bad request"))?;
    let mut parts = line.split_whitespace();
    let (Some(method), Some(path)) = (parts.next(), parts.next()) else { return Err((400, "bad request")) };
    let (method, path) = (method.to_string(), path.to_string());
    let mut headers = Vec::new();
    let mut total = line.len();
    loop {
        let mut h = String::new();
        let n = r.read_line(&mut h).map_err(|_| (400, "bad request"))?;
        total += n;
        if n == 0 || total > MAX_HEADER {
            return Err((431, "headers too large"));
        }
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
    }
    let req = Request { method, path, headers, body: Vec::new() };
    if req.header("transfer-encoding").is_some() {
        return Err((411, "send a Content-Length"));
    }
    Ok(Request { body: read_body(&mut r, &req)?, ..req })
}

fn read_body(r: &mut BufReader<std::io::Take<Within>>, req: &Request) -> Result<Vec<u8>, (u16, &'static str)> {
    let len: usize = req.header("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    if len > MAX_BODY {
        return Err((413, "body too large"));
    }
    r.get_mut().set_limit(len as u64);
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).map_err(|_| (400, "short body"))?;
    Ok(body)
}

fn write_response(conn: &mut TcpStream, status: u16, body: Option<&Value>) {
    respond(conn, status, body, None, &AtomicBool::new(false))
}

/// `stopped` ends a long answer half way: a page picture must not go on after the user switched off.
fn respond(conn: &mut TcpStream, status: u16, body: Option<&Value>, session: Option<&str>, stopped: &AtomicBool) {
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        411 => "Length Required",
        413 => "Payload Too Large",
        _ => "Error",
    };
    let data = body.map(|b| serde_json::to_vec(b).expect("serializable")).unwrap_or_default();
    let mut head = format!("HTTP/1.1 {status} {reason}\r\nConnection: close\r\nContent-Length: {}\r\n", data.len());
    if body.is_some() {
        head.push_str("Content-Type: application/json\r\n");
    }
    if let Some(s) = session {
        head.push_str(&format!("Mcp-Session-Id: {s}\r\n"));
    }
    head.push_str("\r\n");
    let _ = conn.set_write_timeout(Some(WRITE_TIMEOUT));
    let mut sent = conn.write_all(head.as_bytes());
    for (i, part) in data.chunks(64 * 1024).enumerate() {
        if sent.is_err() || (i > 0 && stopped.load(Ordering::SeqCst)) {
            break;
        }
        sent = conn.write_all(part);
    }
    let _ = conn.flush();
    let _ = conn.shutdown(Shutdown::Both);
}

fn serve(mut conn: TcpStream, port: u16, token: &str, stopped: &AtomicBool, service: &dyn Service) {
    // Winsock gives an accepted socket the listener's non-blocking mode: reads would fail with
    // WouldBlock whenever the request is not there yet
    let _ = conn.set_nonblocking(false);
    let req = match read_request(&conn) {
        Ok(r) => r,
        Err((code, _)) => return write_response(&mut conn, code, None),
    };
    // a browser page, or a request meant for some other name, is never served
    let host_ok = req
        .header("host")
        .is_some_and(|h| h == format!("127.0.0.1:{port}") || h == format!("localhost:{port}"));
    if req.header("origin").is_some() || !host_ok {
        return write_response(&mut conn, 403, None);
    }
    let authorized = req
        .header("authorization")
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|t| same(t, token));
    if !authorized {
        return write_response(&mut conn, 401, None);
    }
    if req.path.split('?').next() != Some("/mcp") {
        return write_response(&mut conn, 404, None);
    }
    // accepted just before the server was stopped: it is over for this one too
    if stopped.load(Ordering::SeqCst) {
        return;
    }
    let session = req.header("mcp-session-id");
    match req.method.as_str() {
        // no server-initiated stream (405): the client carries on without one
        "GET" => {
            if let Err(mut conn) = service.stream(session, conn) {
                write_response(&mut conn, 405, None)
            }
        }
        "DELETE" => write_response(&mut conn, 200, None),
        "POST" => {
            // a tool call may wait for the user: the read timeout is for the request only
            let _ = conn.set_read_timeout(None);
            let msg: Value = match serde_json::from_slice(&req.body) {
                Ok(v) => v,
                Err(_) => return write_response(&mut conn, 400, None),
            };
            match service.message(session, &msg) {
                Reply::Body(Some(reply)) => respond(&mut conn, 200, Some(&reply), None, stopped),
                Reply::Body(None) => write_response(&mut conn, 202, None),
                Reply::Hello { body, session } => respond(&mut conn, 200, Some(&body), Some(&session), stopped),
                Reply::Unknown => write_response(&mut conn, 404, None),
            }
        }
        _ => write_response(&mut conn, 405, None),
    }
}

fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// One JSON-RPC message. None for a notification (nothing to answer).
fn rpc(msg: &Value, tools: &RwLock<Vec<Arc<Tool>>>, handler: &Handler) -> Option<Value> {
    let id = msg.get("id")?.clone();
    let method = msg.get("method").and_then(Value::as_str).unwrap_or_default();
    let p = &msg["params"];
    let result = match method {
        "initialize" => {
            let v = p.get("protocolVersion").and_then(Value::as_str).unwrap_or("2025-03-26");
            json!({
                "protocolVersion": v,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "inkwell", "version": env!("CARGO_PKG_VERSION") },
            })
        }
        "ping" => json!({}),
        "tools/list" => {
            let list: Vec<Value> = tools
                .read()
                .unwrap()
                .iter()
                .map(|t| json!({ "name": t.name, "description": t.description, "inputSchema": t.schema }))
                .collect();
            json!({ "tools": list })
        }
        "tools/call" => {
            let name = p.get("name").and_then(Value::as_str).unwrap_or_default();
            let args = crate::ai::gate::parse_args(p.get("arguments"));
            let tool_use = p.pointer("/_meta/claudecode~1toolUseId").and_then(Value::as_str).map(str::to_string);
            tool_result(&handler(name, args, tool_use))
        }
        _ => return Some(error(&id, -32601, &format!("method not found: {method}"))),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

/// A tool's outcome as an MCP `CallToolResult`: text, plus the page picture when there is one. A
/// failure is a result with `isError`, which the model reads and reacts to.
pub fn tool_result(r: &Result<tools::Output, String>) -> Value {
    match r {
        Ok(o) => {
            let mut content = vec![json!({ "type": "text", "text": o.text })];
            if let Some(png) = &o.image {
                let data = base64::engine::general_purpose::STANDARD.encode(png);
                content.push(json!({ "type": "image", "data": data, "mimeType": "image/png" }));
            }
            json!({ "content": content, "isError": false })
        }
        Err(e) => json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
    }
}
