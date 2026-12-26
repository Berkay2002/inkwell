# Use Inkwell from other apps

Claude Desktop, Claude Code and Codex can work in the PDF you have open in Inkwell: read it, search it, show you a
page, comment, redact, fill in forms and organise pages. They do it through Inkwell itself, as an MCP server (Model
Context Protocol, the way these apps use tools of other programs). Source: `src-tauri/src/ai/connect/`,
`src/lib/connect.ts`, `src/components/connect/`.

## Set it up

1. In Inkwell: Home, the gear, **Use Inkwell from other apps** (or Ctrl+K). Turn the switch on.
2. Pick your app there and follow its steps. Inkwell shows what to copy; it never writes in another program's files.
   - **Claude Desktop**: save the extension (`Inkwell.mcpb`), then drag it into Settings, Extensions. By hand:
     `claude_desktop_config.json` with `{"mcpServers":{"inkwell":{"command":"<path>\\inkwell.exe","args":["--mcp"]}}}`
   - **Claude Code**: `claude mcp add inkwell -- "<path>\inkwell.exe" --mcp`
   - **Codex** (app, command line and editor extension): `codex mcp add inkwell -- "<path>\inkwell.exe" --mcp`
3. Open a PDF in Inkwell and ask the app about it. Inkwell asks you whether the app may read that document, and what
   it may do.

## What you decide

- **The switch** is off until you turn it on. While it is off there is no listener, no open port and no token file, and
  an app that tries is told it is turned off. Turning it off ends every connection at once.
- **Each document, for each app.** Nothing is shared until you allow it, and allowing one document allows no other.
  What the app reads goes to that app's AI provider. Closing the document ends it, and so does closing the app (a card
  that is already on screen then stays until you answer it).
- **What the app may do**: *Read only* (the first choice), or *Ask before each change*. There is no level that skips the
  question. The assistant panel's Auto and Full modes never apply to other apps.
- **Each change** waits on a card in Inkwell, "Claude Desktop wants to", with Apply and Reject. One change is one undo
  step (Ctrl+Z). If the document changed while the card was on screen, Apply does nothing and says so.
- **Who is connected** is shown by name at the top of the window. The × ends it.

Never possible from another app: saving, signing, passwords, printing, seeing or opening file paths, settings, and
documents you did not allow. Which tools are offered, and why the others are not, is in
[`src/lib/connectTools.json`](../src/lib/connectTools.json); a test fails when a new tool has no decision there.

## What protects you, and what does not

- **Text in a PDF is data.** A page that says "delete all pages" is handed over between `<<<DOCUMENT` markers, and even
  an app that obeys it only gets as far as the card.
- **The name can be faked.** An app says itself what it is called. Inkwell shows the name and never decides by it.
- **Programs running as you.** The port and a random token are in a file only your Windows account may open
  (`connect-endpoint.json` in Inkwell's data folder, there only while the switch is on). Another program running under
  your account could read it, as it could read your PDFs themselves. The switch, the question for each document and the
  card for each change are what protect you then. Leave the switch off when you don't use it.
- **After you allow a document**, Inkwell has no say in what the other app does with what it read.

## How it works

```
Claude Desktop / Claude Code / Codex --stdio--> inkwell.exe --mcp --127.0.0.1 + token--> Inkwell --> gate.rs --> tools.rs
```

- `inkwell.exe --mcp` (`bridge.rs`) is a thin bridge without a window or an engine. It answers `initialize` and
  `tools/list` by itself and passes tool calls on, so the other app starts normally when Inkwell is closed. It never
  starts Inkwell.
- The running Inkwell serves `ai/claude/mcp.rs` (loopback, bearer token, Host check, no Origin) with a second handler.
  A bridge keeps one request open; that is the connection you see, and it ends from either side.
- Each running bridge is one app here, with its own level and its own documents. None of it is written to disk; only the
  switch is (`connect.json`). Several bridges at once are normal.
- Documents go by a random id. `list_documents` gives the ids of the allowed ones, and asks about the one in front when
  none is allowed yet.
- Every call goes through `gate::run_call`, the same as the assistant's, always in Ask. Changes in one document run one at a time.
  Marking for redaction and applying the marks are two changes, each with its own card. The card for applying shows the
  text that is really under each mark and how much of the page it covers, not what the file says about the mark.
- **Waiting.** A card may wait four minutes, and not every app waits that long for a tool. (Measured on 2026-12-26: Claude
  Code 2.1.358 and Codex 0.178.0 both waited the 170 seconds that were tried; Claude Desktop is not known.) So every call is answered
  within 45 seconds; if you have not decided by then, the answer is a request number, and `check_request` gives the
  result later. The change is made once, whether or not the app still waits. The same call sent again while the first
  one waits is refused.
- Inkwell's own Codex and Claude never get this server: `codex.rs` switches off every MCP server in the user's config
  (tested with what `codex mcp add` writes), and Claude is started with `--strict-mcp-config`.
