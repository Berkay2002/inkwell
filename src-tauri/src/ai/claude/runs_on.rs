//! What the user's `claude` runs on: their subscription (the default), an API key of theirs, or an endpoint of their
//! choice with a key or token of its own. The user picks one in the Claude settings; Inkwell never changes it.
//!
//! The key goes into the environment of the `claude` Inkwell starts and nowhere else: not into a settings file, a
//! start argument, a log or a message. It is kept in the Windows Credential Manager.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zeroize::Zeroizing;

/// The three choices; there are no others.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RunsOnName {
    #[default]
    Subscription,
    Key,
    Endpoint,
}

/// A key or token. It has no `Debug` that shows it, and no way into a file through serde.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(Zeroizing<String>);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(…)")
    }
}

/// What the Credential Manager takes.
const MAX_SECRET: usize = 2560;

impl Secret {
    pub fn new(raw: String) -> Result<Self, String> {
        let raw = Zeroizing::new(raw);
        let s = raw.trim();
        if s.is_empty() {
            return Err("Paste the key first.".into());
        }
        if s.len() > MAX_SECRET || !s.chars().all(|c| c.is_ascii_graphic()) {
            return Err("That does not look like a key: it has spaces or other characters a key cannot have, or it is too long.".into());
        }
        Ok(Self(Zeroizing::new(s.to_string())))
    }
}

/// An address that takes Claude's requests instead of Anthropic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Endpoint {
    pub address: String,
    /// Its key is sent as a bearer token (`Authorization`) instead of an API key (`x-api-key`).
    pub token: bool,
}

/// The user's choice without its key, as `claude.json` keeps it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Choice {
    pub runs_on: RunsOnName,
    pub endpoint: Option<Endpoint>,
}

/// The choice with its key, for one question. No key: it was removed, and nothing runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunsOn {
    Subscription,
    Key(Option<Secret>),
    Endpoint(Endpoint, Option<Secret>),
}

impl RunsOn {
    pub fn name(&self) -> RunsOnName {
        match self {
            RunsOn::Subscription => RunsOnName::Subscription,
            RunsOn::Key(_) => RunsOnName::Key,
            RunsOn::Endpoint(..) => RunsOnName::Endpoint,
        }
    }

    /// Where the document goes when that is not Anthropic.
    pub fn address(&self) -> Option<&str> {
        match self {
            RunsOn::Endpoint(e, _) => Some(&e.address),
            _ => None,
        }
    }

    fn secret(&self) -> Option<&Secret> {
        match self {
            RunsOn::Subscription => None,
            RunsOn::Key(s) | RunsOn::Endpoint(_, s) => s.as_ref(),
        }
    }

    /// The variable that carries the key.
    fn variable(&self) -> Option<&'static str> {
        match self {
            RunsOn::Subscription => None,
            RunsOn::Endpoint(Endpoint { token: true, .. }, _) => Some("ANTHROPIC_AUTH_TOKEN"),
            _ => Some("ANTHROPIC_API_KEY"),
        }
    }

    /// Adds what `claude` needs for this to the allowlisted environment. An endpoint never goes without its own key:
    /// Claude Code would send the user's subscription login to that address.
    pub fn add_to(&self, env: &mut Vec<(String, String)>) -> Result<(), String> {
        let Some(var) = self.variable() else { return Ok(()) };
        let Some(Secret(key)) = self.secret() else {
            return Err(match self.address() {
                Some(a) => format!("There is no key saved for {a}. Add one in the Claude settings, or choose something else for Claude to run on."),
                None => "There is no API key saved. Add one in the Claude settings, or choose your subscription there.".into(),
            });
        };
        if let Some(a) = self.address() {
            env.push(("ANTHROPIC_BASE_URL".into(), a.into()));
            if let Some(host) = local_host(a) {
                // an address on this computer is not reached through the user's proxy
                let old = env.iter().find(|(k, _)| k.eq_ignore_ascii_case("NO_PROXY")).map(|(_, v)| format!("{v},"));
                env.retain(|(k, _)| !k.eq_ignore_ascii_case("NO_PROXY"));
                env.push(("NO_PROXY".into(), old.unwrap_or_default() + &host));
            }
        }
        env.push((var.into(), key.to_string()));
        Ok(())
    }

    /// Holds the account `claude` reports (before the first question) against the choice.
    pub fn check(&self, account: &Value) -> Result<(), String> {
        let says = |k: &str, own: &[&str]| account.get(k).and_then(Value::as_str).filter(|v| !own.contains(v));
        let used = says("apiProvider", &["firstParty"])
            .or(says("apiKeySource", &["none", "oauth"]))
            .or(says("tokenSource", &["none", "claude.ai"]));
        self.held_against(used)
    }

    /// The same for the event at the start of every answer, which only names the source of an API key.
    pub fn check_key_source(&self, source: Option<&str>) -> Result<(), String> {
        let used = source.filter(|s| !["none", "oauth"].contains(s));
        match (source, self.variable()) {
            (None, _) | (Some(_), Some("ANTHROPIC_AUTH_TOKEN")) if used.is_none() => Ok(()),
            _ => self.held_against(used),
        }
    }

    fn held_against(&self, used: Option<&str>) -> Result<(), String> {
        if used == self.variable() {
            return Ok(());
        }
        let is = used.map_or("your Claude subscription".into(), |u| format!("something else ({u})"));
        let chosen = match self {
            RunsOn::Subscription => "your Claude subscription",
            RunsOn::Key(_) => "your API key",
            RunsOn::Endpoint(e, _) => &e.address,
        };
        Err(format!(
            "Claude Code says it runs on {is}, but the Claude settings say {chosen}. Inkwell stopped, so nothing was \
             sent. Check the Claude settings, or how you are signed in to Claude Code."
        ))
    }

    /// The sentence for a sign-in, key or token that was refused.
    pub fn refused(&self) -> String {
        match self {
            RunsOn::Subscription => "You are not signed in to Claude. Run `claude login` in a terminal, then try again.".into(),
            RunsOn::Key(_) => "Anthropic refused your API key. Check it in the Claude settings.".into(),
            RunsOn::Endpoint(e, _) => format!("{} refused its key. Check the address and the key in the Claude settings.", e.address),
        }
    }

    pub fn limit(&self) -> String {
        match self {
            RunsOn::Subscription => "Your Claude usage limit is reached.".into(),
            RunsOn::Key(_) => "The limit of your API key is reached.".into(),
            RunsOn::Endpoint(e, _) => format!("{} says its usage limit is reached.", e.address),
        }
    }

    /// A key or endpoint that fails is said at once; Claude Code itself would try again for minutes. (With the
    /// subscription its own patience is right: it renews the login by itself.)
    pub fn given_up(&self, retry: &Value) -> Option<String> {
        if *self == RunsOn::Subscription {
            return None;
        }
        match (retry["error_status"].as_u64(), retry["attempt"].as_u64().unwrap_or(0)) {
            (Some(401 | 403), _) => Some(self.refused()),
            (None, 4..) => Some(format!("{} does not answer. Check the connection, or the Claude settings.", self.address().unwrap_or("Anthropic"))),
            _ => None,
        }
    }

    /// `text` without the key, should an endpoint repeat it in its answer to a request.
    pub fn without_key(&self, text: String) -> String {
        self.secret().map_or(text.clone(), |Secret(k)| text.replace(k.as_str(), "•••"))
    }
}

/// The host of an address on this computer.
fn local_host(address: &str) -> Option<String> {
    let host = tauri::Url::parse(address).ok()?.host_str()?.to_string();
    let ip = host.trim_matches(['[', ']']).parse::<std::net::IpAddr>();
    (host == "localhost" || ip.is_ok_and(|ip| ip.is_loopback())).then_some(host)
}

/// An endpoint's address as it is kept, shown and used: https, or http on this computer, and nothing hidden in it.
pub fn vet_address(raw: &str) -> Result<String, String> {
    let u = tauri::Url::parse(raw.trim()).map_err(|_| "Enter the whole address, such as https://claude.example.com.".to_string())?;
    if u.host_str().is_none() || !(u.scheme() == "https" || u.scheme() == "http" && local_host(u.as_str()).is_some()) {
        return Err("The address must begin with https://. Only an address on this computer (localhost) may use http://.".into());
    }
    if !u.username().is_empty() || u.password().is_some() || u.query().is_some() || u.fragment().is_some() {
        return Err("Enter the address alone, without a name, a password or anything after a ? or #.".into());
    }
    Ok(u.as_str().trim_end_matches('/').to_string())
}

/// Where the keys are: one place for the API key, one for the endpoint's.
pub trait Keys: Send + Sync {
    fn get(&self, of: RunsOnName) -> Option<Secret>;
    /// `None` removes it.
    fn set(&self, of: RunsOnName, key: Option<&Secret>) -> Result<(), String>;
}

/// The Windows Credential Manager, where the user can see and remove them too.
pub struct CredentialManager {
    /// Behind the entries' names: a scratch run (`INKWELL_DATA_DIR`) keeps its own, like every other setting.
    scratch: String,
}

impl CredentialManager {
    pub fn new() -> Self {
        Self { scratch: std::env::var("INKWELL_DATA_DIR").unwrap_or_default() }
    }

    #[cfg(windows)]
    fn target(&self, of: RunsOnName) -> Vec<u16> {
        let name = if of == RunsOnName::Endpoint { "Inkwell: key for Claude's endpoint" } else { "Inkwell: API key for Claude" };
        wide(format!("{name} {}", self.scratch).trim_end())
    }
}

#[cfg(windows)]
impl Keys for CredentialManager {
    fn get(&self, of: RunsOnName) -> Option<Secret> {
        use windows_sys::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CREDENTIALW, CredFree, CredReadW};
        let target = self.target(of);
        let mut c: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: `target` ends in a zero; on success `c` is one credential, wiped and freed below.
        unsafe {
            if CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut c) == 0 {
                return None;
            }
            let (at, len) = ((*c).CredentialBlob, (*c).CredentialBlobSize as usize);
            let text = if at.is_null() { String::new() } else { String::from_utf8_lossy(std::slice::from_raw_parts(at, len)).into_owned() };
            if !at.is_null() {
                std::ptr::write_bytes(at, 0, len);
            }
            CredFree(c.cast());
            Secret::new(text).ok()
        }
    }

    fn set(&self, of: RunsOnName, key: Option<&Secret>) -> Result<(), String> {
        use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, GetLastError};
        use windows_sys::Win32::Security::Credentials::{
            CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredWriteW,
        };
        let mut target = self.target(of);
        // SAFETY: every pointer is to a live buffer that ends in a zero, or has its length beside it.
        unsafe {
            let Some(Secret(k)) = key else {
                let gone = CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) != 0 || GetLastError() == ERROR_NOT_FOUND;
                return gone.then_some(()).ok_or("Windows did not remove the key.".into());
            };
            let mut user = wide("Inkwell");
            let c = CREDENTIALW {
                Type: CRED_TYPE_GENERIC,
                TargetName: target.as_mut_ptr(),
                UserName: user.as_mut_ptr(),
                CredentialBlob: k.as_ptr().cast_mut(),
                CredentialBlobSize: k.len() as u32,
                // this Windows account, on this computer: it does not roam
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                ..Default::default()
            };
            (CredWriteW(&c, 0) != 0).then_some(()).ok_or("Windows did not save the key.".into())
        }
    }
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

#[cfg(not(windows))]
impl Keys for CredentialManager {
    fn get(&self, _: RunsOnName) -> Option<Secret> {
        None
    }
    fn set(&self, _: RunsOnName, _: Option<&Secret>) -> Result<(), String> {
        Err("Inkwell keeps keys only on Windows.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn secret(s: &str) -> Option<Secret> {
        Some(Secret::new(s.into()).unwrap())
    }

    #[test]
    fn an_address_is_https_or_on_this_computer_and_hides_nothing() {
        for (raw, kept) in [
            (" https://Gateway.Example.com/ ", "https://gateway.example.com"),
            ("https://example.com:8443/claude/", "https://example.com:8443/claude"),
            ("http://localhost:4000", "http://localhost:4000"),
            ("http://127.0.0.1:4000", "http://127.0.0.1:4000"),
            ("http://[::1]:4000", "http://[::1]:4000"),
        ] {
            assert_eq!(vet_address(raw).as_deref(), Ok(kept));
        }
        for bad in [
            "",
            "example.com",
            "http://example.com",
            "http://localhost.example.com",
            "http://127.0.0.1.example.com",
            "http://192.168.1.4",
            "file:///C:/x",
            "https://me:pw@example.com",
            "https://example.com?key=1",
            "https://example.com/#x",
        ] {
            assert!(vet_address(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_key_shows_in_no_debug_text_and_no_message() {
        let s = secret("  sk-made-up\n").unwrap();
        assert_eq!(s.0.as_str(), "sk-made-up");
        let on = RunsOn::Endpoint(Endpoint { address: "https://e.example".into(), token: true }, Some(s));
        assert!(!format!("{on:?}").contains("made-up"));
        assert_eq!(on.without_key("bad key sk-made-up!".into()), "bad key •••!");
        for bad in ["", "  ", "two words", "a\nb", "ключ"] {
            let e = Secret::new(bad.into()).unwrap_err();
            assert!(bad.trim().is_empty() || !e.contains(bad), "{e}");
        }
        assert!(Secret::new("x".repeat(MAX_SECRET + 1)).is_err());
    }

    /// The reports are those of Claude Code 2.1.358.
    #[test]
    fn what_claude_reports_must_be_what_the_user_chose() {
        let end = |token| RunsOn::Endpoint(Endpoint { address: "https://e.example".into(), token }, secret("k"));
        let (sub, key) = (RunsOn::Subscription, RunsOn::Key(secret("k")));
        let plan = json!({ "subscriptionType": "Claude Max", "apiProvider": "firstParty" });
        let signed_out = json!({ "tokenSource": "none", "apiProvider": "firstParty" });
        let by_key = json!({ "tokenSource": "claude.ai", "apiKeySource": "ANTHROPIC_API_KEY", "apiProvider": "firstParty" });
        let by_token = json!({ "tokenSource": "ANTHROPIC_AUTH_TOKEN", "apiProvider": "firstParty" });
        let console = json!({ "tokenSource": "none", "apiKeySource": "/login managed key", "apiProvider": "firstParty" });
        let cloud = json!({ "apiProvider": "bedrock" });
        for (report, fits) in [
            (&plan, [true, false, false, false]),
            (&signed_out, [true, false, false, false]),
            (&by_key, [false, true, true, false]),
            (&by_token, [false, false, false, true]),
            (&console, [false; 4]),
            (&cloud, [false; 4]),
        ] {
            let got = [&sub, &key, &end(false), &end(true)].map(|on| on.check(report).is_ok());
            assert_eq!(got, fits, "{report}");
        }
        for (source, fits) in [
            (None, [true, true, true]),
            (Some("none"), [true, false, true]),
            (Some("ANTHROPIC_API_KEY"), [false, true, false]),
            (Some("apiKeyHelper"), [false, false, false]),
        ] {
            assert_eq!([&sub, &key, &end(true)].map(|on| on.check_key_source(source).is_ok()), fits, "{source:?}");
        }
    }

    #[test]
    fn an_endpoint_gets_its_own_key_or_nothing_and_a_local_one_no_proxy() {
        let e = |a: &str, token| Endpoint { address: a.into(), token };
        let mut env = vec![("no_proxy".to_string(), "intra".to_string())];
        assert!(RunsOn::Endpoint(e("https://e.example", true), None).add_to(&mut env).is_err());
        assert!(RunsOn::Key(None).add_to(&mut env).is_err());
        assert_eq!(env.len(), 1, "nothing is half set");
        RunsOn::Endpoint(e("http://127.0.0.1:9", true), secret("t")).add_to(&mut env).unwrap();
        let want = [("ANTHROPIC_BASE_URL", "http://127.0.0.1:9"), ("NO_PROXY", "intra,127.0.0.1"), ("ANTHROPIC_AUTH_TOKEN", "t")];
        assert_eq!(env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect::<Vec<_>>(), want);
    }

    /// Made-up keys under a name of their own.
    #[cfg(windows)]
    #[test]
    fn the_credential_manager_keeps_replaces_and_removes_a_key() {
        let (m, of) = (CredentialManager { scratch: format!("(test {})", std::process::id()) }, RunsOnName::Endpoint);
        for k in ["made-up-1", "made-up-2"] {
            m.set(of, secret(k).as_ref()).unwrap();
            assert_eq!(m.get(of), secret(k));
        }
        m.set(of, None).unwrap();
        assert_eq!(m.get(of), None);
        m.set(of, None).unwrap(); // already gone
    }
}
