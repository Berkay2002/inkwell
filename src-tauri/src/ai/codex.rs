//! Finding the user's Codex CLI and starting `codex app-server` lean (no MCP servers, no skills,
//! no tools): nothing from the user's own setup (notify hook, memories, MCP servers) fires for a PDF question.
//!
//! Codex 0.180 has `isolatedDynamicTools` for this (chat.rs `ensure_thread`): the model then gets Inkwell's
//! tools and instructions and nothing else. 0.159 and 0.178 ignore that field, so the settings below stay for them.
//! What is left there: exec's runtime (no fs/net/process), clock, wait, request_user_input, an apply_patch without
//! an environment to run in, and the text of the user's own `~/.codex/AGENTS.md`.

use super::rpc::SpawnSpec;
use std::path::PathBuf;

/// `-c key=value` overrides, checked with codex 0.159, 0.178 and 0.180. 0.159 ignores a key it doesn't know;
/// 0.178 and 0.180 refuse to start, see `without_refused`.
const LEAN: &[&str] = &[
    "project_doc_max_bytes=0",
    "skills.include_instructions=false",
    "include_permissions_instructions=false",
    "include_apps_instructions=false",
    "include_collaboration_mode_instructions=false",
    "include_environment_context=false",
    "web_search=\"disabled\"",
    "history.persistence=\"none\"",
    "check_for_update_on_startup=false",
    "analytics.enabled=false",
    "notify=[]",
    "features.memories=false",
    "features.guardian_approval=false",
    "features.prevent_idle_sleep=false",
    // no spawn_agent and its family, nor the text about them (`features.multi_agent=false` leaves both)
    "agents.enabled=false",
];

const OFF_FEATURES: &[&str] = &[
    "apps",
    "plugins",
    "remote_plugin",
    "hooks",
    "goals",
    "multi_agent",
    "skill_search",
    "tool_suggest",
    "browser_use",
    "browser_use_external",
    "computer_use",
    "image_generation",
    "sleep_tool",
    "view_image",
    "shell_snapshot",
    "workspace_dependencies",
    "worktrees",
    // NOT "code_mode_host": codex 0.159 reaches dynamic tools through it. With it off the model is told
    // "tool host is disabled" and never sends `item/tool/call` (checked against the real server).
    "realtime_conversation",
    "shell_tool",
    "unified_exec",
];

pub fn codex_home() -> PathBuf {
    match std::env::var_os("CODEX_HOME") {
        Some(h) if !h.is_empty() => PathBuf::from(h),
        _ => std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(|h| PathBuf::from(h).join(".codex"))
            .unwrap_or_else(|| PathBuf::from(".codex")),
    }
}

/// `INKWELL_CODEX`, then the per-user Windows install, then `codex.exe` on PATH.
pub fn resolve_binary() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("INKWELL_CODEX").map(PathBuf::from) {
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let p = PathBuf::from(local).join(r"Programs\OpenAI\Codex\bin\codex.exe");
        if p.is_file() {
            return Some(p);
        }
    }
    let name = if cfg!(windows) { "codex.exe" } else { "codex" };
    std::env::var_os("PATH").and_then(|path| std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file()))
}

/// Names of the servers in config.toml's `mcp_servers` table, however they are written
/// (`[mcp_servers.x]`, `[mcp_servers]` + `x = {..}`, `mcp_servers.x.command = ..`, an inline table),
/// as `-c` key path segments. `-c` can't empty a table, so each one is switched off by name.
pub fn mcp_server_names(config: &str) -> Vec<String> {
    let Ok(doc) = config.parse::<toml::Table>() else {
        // Not valid TOML (codex itself will complain): fall back to spotting `[mcp_servers.x]` headers.
        return scan_headers(config);
    };
    let Some(toml::Value::Table(servers)) = doc.get("mcp_servers") else { return Vec::new() };
    servers.keys().map(|k| key_segment(k)).collect()
}

fn key_segment(k: &str) -> String {
    if !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        k.to_string()
    } else {
        format!("\"{}\"", k.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

fn scan_headers(config: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in config.lines() {
        let Some(rest) = line.trim().strip_prefix('[') else { continue };
        let Some(rest) = rest.strip_prefix("mcp_servers.") else { continue };
        let name = if let Some(q) = rest.strip_prefix('"') {
            match q.find('"') {
                Some(end) => format!("\"{}\"", &q[..end]),
                None => continue,
            }
        } else {
            let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-')).unwrap_or(rest.len());
            if end == 0 {
                continue;
            }
            rest[..end].to_string()
        };
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

pub fn server_args(config: &str) -> Vec<String> {
    let mut a = vec!["app-server".to_string()];
    let mut c = |v: String| {
        a.push("-c".into());
        a.push(v);
    };
    for o in LEAN {
        c((*o).to_string());
    }
    for f in OFF_FEATURES {
        c(format!("features.{f}=false"));
    }
    for n in mcp_server_names(config) {
        c(format!("mcp_servers.{n}.enabled=false"));
    }
    a
}

/// Codex ended at once because it doesn't know one of the settings above (a later version dropped it): takes that
/// one out, so it can be started again. Not for an MCP server's setting: without it that server would run.
pub fn without_refused(args: &mut Vec<String>, stderr: &str) -> bool {
    let Some(key) = stderr.split("unknown configuration field `").nth(1).and_then(|s| s.split('`').next()) else {
        return false;
    };
    let ours = LEAN.iter().any(|o| o.split('=').next() == Some(key))
        || key.strip_prefix("features.").is_some_and(|f| OFF_FEATURES.contains(&f));
    let at = args.windows(2).position(|w| w[0] == "-c" && w[1].split('=').next() == Some(key));
    match at {
        Some(i) if ours => {
            args.drain(i..i + 2);
            true
        }
        _ => false,
    }
}

pub fn spawn_spec() -> Option<SpawnSpec> {
    let program = resolve_binary()?;
    let config = std::fs::read_to_string(codex_home().join("config.toml")).unwrap_or_default();
    Some(SpawnSpec { program, args: server_args(&config), cwd: std::env::temp_dir() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_mcp_servers_including_quoted_and_subtables() {
        let cfg = r#"
model = "x"
[mcp_servers.github]
command = "npx"
[mcp_servers.github.env]
TOKEN = "a"
  [mcp_servers."my server"]
url = "http://x"
[mcp_servers.fs-tools_2]
[projects.'C:\a']
"#;
        let mut names = mcp_server_names(cfg);
        names.sort();
        assert_eq!(names, ["\"my server\"", "fs-tools_2", "github"]);
    }

    #[test]
    fn finds_servers_written_as_a_table_of_inline_tables() {
        let cfg = "[mcp_servers]\nfoo = { command = \"x\", args = [\"a\"] }\n\"b r\" = { url = \"http://x\" }\n";
        let mut names = mcp_server_names(cfg);
        names.sort();
        assert_eq!(names, ["\"b r\"", "foo"]);
    }

    #[test]
    fn finds_servers_written_with_dotted_keys() {
        let cfg = "mcp_servers.foo.command = \"npx\"\nmcp_servers.foo.args = [\"-y\"]\nmcp_servers.bar.url = \"http://x\"\n[other]\nx = 1\n";
        let mut names = mcp_server_names(cfg);
        names.sort();
        assert_eq!(names, ["bar", "foo"]);
        // and inside a header, mixed with a sub-table
        let cfg = "[mcp_servers.a]\ncommand = \"c\"\n[mcp_servers.a.env]\nK = \"v\"\n";
        assert_eq!(mcp_server_names(cfg), ["a"]);
    }

    /// docs/connect.md: with Inkwell added to the user's Codex, Inkwell's own Codex must not get it as well.
    #[test]
    fn inkwell_itself_is_switched_off_as_codex_mcp_add_writes_it() {
        // codex-cli 0.178.0, `codex mcp add inkwell -- "C:\Program Files\Inkwell\inkwell.exe" --mcp`
        let cfg = "[mcp_servers.inkwell]\ncommand = 'C:\\Program Files\\Inkwell\\inkwell.exe'\nargs = [\"--mcp\"]\n";
        assert!(server_args(cfg).windows(2).any(|w| w[0] == "-c" && w[1] == "mcp_servers.inkwell.enabled=false"));
    }

    #[test]
    fn only_a_setting_of_our_own_is_taken_out_when_codex_refuses_it() {
        // codex-cli 0.178.0 and 0.180.0, word for word
        let said = |k: &str| {
            format!("Error: unknown configuration field `{k}` for -c/--config. Use a dedicated flag or set the key in config.toml.")
        };
        let all = server_args("[mcp_servers.a]\n");
        for key in ["features.worktrees", "agents.enabled", "history.persistence"] {
            let mut a = all.clone();
            assert!(without_refused(&mut a, &said(key)), "{key}");
            assert_eq!(a.len(), all.len() - 2);
            assert!(!a.iter().any(|x| x.starts_with(key)), "{key}");
            assert!(!without_refused(&mut a, &said(key)), "a second refusal of {key} must not start a loop");
        }
        for other in [said("mcp_servers.a.enabled"), said("something.else"), "Error: no such model".into(), String::new()] {
            let mut a = all.clone();
            assert!(!without_refused(&mut a, &other), "{other}");
            assert_eq!(a, all);
        }
    }

    #[test]
    fn an_unparsable_config_still_gets_the_header_scan() {
        assert_eq!(mcp_server_names("[mcp_servers.a]\nbroken = \n"), ["a"]);
    }

    #[test]
    fn the_code_mode_host_stays_on_because_dynamic_tools_ride_on_it() {
        let a = server_args("");
        assert!(!a.iter().any(|x| x.contains("code_mode_host")), "{a:?}");
        // and nothing that would give the model a shell of its own is on
        for f in ["shell_tool", "unified_exec", "apps", "plugins"] {
            assert!(a.iter().any(|x| *x == format!("features.{f}=false")), "{f}");
        }
    }

    #[test]
    fn args_start_with_app_server_and_disable_every_server() {
        let a = server_args("[mcp_servers.a]\n[mcp_servers.b]\n");
        assert_eq!(a[0], "app-server");
        assert!(a.windows(2).any(|w| w[0] == "-c" && w[1] == "mcp_servers.a.enabled=false"));
        assert!(a.windows(2).any(|w| w[0] == "-c" && w[1] == "mcp_servers.b.enabled=false"));
        assert!(a.windows(2).any(|w| w[0] == "-c" && w[1] == "features.shell_tool=false"));
        assert!(a.windows(2).any(|w| w[0] == "-c" && w[1] == "notify=[]"));
    }
}
