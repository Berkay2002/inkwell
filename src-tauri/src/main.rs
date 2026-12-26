// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // started by Claude Desktop, Claude Code or Codex: a bridge to the running app, no window (docs/connect.md)
    if std::env::args().nth(1).as_deref() == Some("--mcp") {
        return inkwell_lib::ai::connect::app::run_bridge();
    }
    inkwell_lib::run()
}
