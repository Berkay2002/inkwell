# Claude as the assistant's second provider

The assistant (`src-tauri/src/ai/`) answers through the user's own subscription, with the CLI they
already have installed and signed in. Codex (ChatGPT) was the only provider; Claude (Claude Code)
is the second. The user picks one per document; Codex stays the default.

Tested against **Claude Code 2.1.296** on Windows 11. The protocol below is what that version
writes; Inkwell never relies on anything it did not see there, and treats an event it does not know
as noise.

## What Inkwell does and does not do

Hard line, enforced in `ai/claude/exe.rs` and `ai/claude/runs_on.rs` and covered by tests:

* never reads, copies, refreshes, stores or prints Claude credentials or tokens (the login stays
  where `claude login` put it; only the CLI touches it);
* uses the user's Claude subscription. An API key or another address is used only when the user chose it in the
  Claude settings ([below](#what-claude-runs-on)), never because it happens to be there and never as a way out;
* the child's environment is an **allowlist**, not a filter: only the variables a Windows program
  needs (PATH, PATHEXT, SystemRoot, TEMP/TMP, USERPROFILE/HOME, APPDATA/LOCALAPPDATA, ProgramData,
  the ProgramFiles family, LANG/LC_ALL, the proxy and CA-bundle variables; on Linux and macOS also
  USER, LOGNAME, TMPDIR, SHELL, TZ and `LC_*` / `XDG_*`) plus `CLAUDE_CONFIG_DIR` and
  `CLAUDE_CODE_GIT_BASH_PATH` reach it. Every other variable of Inkwell's process, including any
  `CLAUDE*` / `ANTHROPIC*` one (an Inkwell started from a Claude Code terminal would pass on that
  session's ids and message socket) and every unrelated secret, stays out;
* so an API key, a token, another address or a cloud provider switch in the user's own environment does not reach Claude
  either: a user who is signed in with a subscription runs on that, without a question;
* never uses `--bare`, never modifies or bundles the binary. The executable is found, not shipped:
  the file the user picked, then `INKWELL_CLAUDE`, `PATH`, `%USERPROFILE%\.local\bin`, the npm global
  folder. An npm `claude.cmd` shim is resolved to the real `claude.exe` it starts; batch files are
  never run.
* the picked file never comes from the webview. "Choose claude.exe…" opens the native file dialog
  from Rust (`ai_pick_claude_path`); Rust checks that it is an absolute local path (no `\\server\share`
  or device path), named `claude.exe` / `claude` (or the npm `claude.cmd` shim), and that
  `--version` answers `… (Claude Code)`, then keeps it in `claude.json` in the app config folder and
  restores it, vetted again, at startup. `ai_claude_setup` reads it back, `ai_clear_claude_path` forgets
  it. Nothing about it is in `localStorage` (a path saved there by an earlier build is ignored);
* Claude Code writes its usual local session transcripts for a chat (under `~/.claude/projects`),
  as it does for any `claude -p` run, and Inkwell resumes a conversation from that id. Inkwell itself
  persists nothing of the chat; it stores only the Claude settings (`claude.json`, which never holds a key);
* every value on the child's command line is attached to its flag (`--model=<id>`, `--effort=<level>`,
  `--resume=<uuid>`), the model id has to be one of the CLI's own list or plain letters, digits and
  `. _ - [ ]` that does not begin with a dash, and a conversation id has to be a UUID: the webview
  cannot turn a value into another option (`--model --bare`).

## The child

One long-lived `claude` per open document chat, in a private temp directory (its working directory,
holding an `mcp.json`), started with `env_clear` plus the filtered environment. The directory is
`inkwell-claude-<32 random hex digits>` (128 bits from the OS), made with `create_dir` so a name that
already exists is an error, with mode 0700 on unix; `mcp.json` is written with `create_new` (a
planted file or link is an error, never written through), mode 0600 on unix (`ai/claude/private.rs`).
A shared `/tmp` therefore gives another local user neither the token nor a way to plant a link.

```
claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages
       --tools "" --strict-mcp-config --mcp-config <dir>\mcp.json --allowedTools mcp__inkwell__*
       --setting-sources "" --disable-slash-commands --permission-prompts none
       --system-prompt <BASE_INSTRUCTIONS> [--model=<id>] [--effort=<level>] [--resume=<session_id>]
       [--autocompact 100k]
```

* `--tools ""`: none of Claude Code's own tools (no shell, no file access). It can only call what
  Inkwell's MCP server lists.
* `--setting-sources ""` and `--disable-slash-commands`: none of the user's settings, hooks, plugins,
  skills or CLAUDE.md files reach the child.
* `--permission-prompts none`: a call that would still prompt is denied, never a wait nobody answers.
  (Present in 2.1.296's `--help`; `--permission-mode` is left at its default, because the value
  `default` is not among that version's documented choices.)
* `--autocompact 100k`: the CLI's own switch for the window after which it compacts the conversation
  itself (`claude --help`: "auto, or 100k–1M tokens"; 2.1.296 rejects anything else at parse time with
  "It must be 'auto', or between 100k and 1M"). It is a flag on the child, so no settings file of the
  user's is touched, and no environment variable is involved. It is only passed when the CLI's own
  `--help` lists it (asked once per executable): an older CLI would refuse to start with an unknown
  option. 100k is the smallest value the CLI accepts.
* The child lives in a Job object with kill-on-close: it dies with Inkwell however Inkwell dies.
* A new child is first asked for its account (`initialize`, answered in about 0.15 s without a model call). One that does
  not answer within 30 s, or runs on anything but what the user chose, is stopped before the question is sent.
* A turn is one `user` message on stdin; the `system/init` event at the start of every turn carries
  the `session_id` (kept for `--resume` if the child has to be restarted) and `apiKeySource`, which is held
  against the choice once more.
* Cancel: a `control_request` `interrupt`; the child stays alive and the turn ends as `Cancelled`.
  An interrupt not answered within 5 s kills the child (the next turn resumes with `--resume`).

### Events mapped to `ChatEvent`

| Claude Code (stream-json) | ChatEvent |
|---|---|
| start of turn | `Status(reading)` while the document is prepared, `Status(connecting)` while the child starts, `Status(thinking)` once the question is sent |
| `stream_event` `content_block_delta` `text_delta` | `Delta` |
| text streamed before a tool call in the same turn | `Reset` (new event: the lead-in is not the answer) |
| `assistant` `tool_use` + the MCP `tools/call` | `Activity` (waiting / running / done / failed / rejected) |
| `result` `success` | `Done` with the answer, citations, follow-ups, timings and `usage` |
| `result` `error_during_execution` after an interrupt | `Cancelled` |
| auth error, `rate_limit`, hung child, a helper that fails | `Error { hint: login / limit / dead / helper }` |
| no key, or a key or address that fails; Claude runs on something else; the destination changed | `Error { hint: key / account / consent }` |

The answer contract is the same as Codex's: cited tasks answer with the JSON object of
`text::CITE_RULES`, parsed tolerantly (code fences allowed), partial text streamed from the
`answer` field.

## Tools (MCP)

`ai/tools.rs` is the one registry; both providers serve all of it. The MCP server
(`ai/claude/mcp.rs`) is streamable HTTP with JSON responses:

* bound to `127.0.0.1` on an OS-picked port, only for the life of that child;
* every request needs the bearer token made for that child (256 random bits; it is in the private
  `mcp.json`, never on a command line), a `Host` naming that exact address, and no `Origin` header;
* a call runs through `ai/gate.rs`, the same gate Codex's dynamic tools use: permission mode
  (`ask` / `auto` / `full`), the Apply / Reject card, the activity trail, the tool's own class
  (Read / Edit / Destructive). A new tool added to the registry needs no provider code;
* the approval wait outlives Claude Code's MCP tool timeout by design: `MCP_TOOL_TIMEOUT` is set
  above the approval limit (4 min) so a slow user is not turned into a failure by the CLI.

## Edits keep the conversation

An edit to the document used to start a new Codex thread. Now, for **both** providers, the thread
and the model's memory of the chat stay; the excerpts it was sent are forgotten (their ids may mean
something else) and the next question is prefixed with `text::CHANGED_NOTE`:
"The document changed since your earlier reads; re-read before relying on them."

## Status and sign-in

`status` runs `claude --version` and `claude auth status` (JSON on stdout), and asks for the model
list and the account with the `initialize` control request of a short-lived, tool-less child.
Three states, all in the panel:

* not installed: an install link (copyable) and "Choose claude.exe…" (the native file dialog; the
  chosen file is shown with a "Forget" button);
* not signed in: "Run `claude login` in a terminal" with a copy button; Inkwell never opens a login
  flow, never sees the password or token;
* signed in: the plan type (`max`, `pro`, …) next to the provider name in the picker.

With an API key or an endpoint there is no sign-in to ask about; the short-lived child then reports whether it uses that key.

## UI

* Provider picker (Codex | Claude) in the panel header of all three layouts and in the "…" menu,
  per document; the last choice is remembered for new documents (`inkwell.ai` in localStorage).
  Switching starts a new chat (a thread cannot move between CLIs) and is refused while an answer
  streams.
* The model list and effort come from the provider (Claude's from the CLI's own `initialize`
  answer, with a fixed fallback); each provider keeps its own choice. A model id or effort from the
  other provider is never sent.
* Claude starts on **Haiku, medium effort** (`claudeModel` "haiku", `claudeEffort` "medium") for new
  installs and for settings saved while nothing had been chosen (stored `null`); a choice made in the
  picker is kept. If the CLI's list does not offer the model, the CLI's own default is used.
* The provider's sign (the OpenAI mark for Codex; a plain chat icon for Claude, since Anthropic allows its names in
  plain text but not its logos; `providerMarks.tsx`) is on the toolbar toggle, the picker, its menu rows and the
  sign-in / consent cards.
  Screens (`scripts/provider-shots.mjs`, the real status of the installed CLI):
* Consent is per provider: "Send this document to Anthropic?" for Claude, or the address the user chose instead, with a
  sentence on what pays for it.

## Tests

`cargo test --lib ai::` with `ai/claude/fake_claude.mjs` (a node script speaking the protocol
above): event mapping, streaming of the cited answer, a tool call through the MCP server with
approve and deny, the missing bearer token, cancel (interrupt and the kill after an ignored
interrupt), `--resume` with the id, a child that dies once, a hung child, credential variables
stripped (and only the allowlist passed), the subscription used whatever key lies in the environment, a chosen key and
an endpoint on 127.0.0.1 (used, removed, refused, not answering), a report that does not match the choice, not installed, not logged in, usage limit, a model id that
looks like an option refused before a child starts, a non-UUID conversation id not resumed, a file
that is not Claude Code (or not named like it, relative, or a network path) never chosen. The Codex tests are unchanged except the replaced
"edited document gets a new thread" (see above). Frontend: `src/lib/aiStore.test.ts`.

## What Claude runs on

Three choices in the Claude settings, the same for both ways to run it (`ai/claude/runs_on.rs`):

| Choice | What the child gets | What it must report |
|---|---|---|
| **Your Claude subscription** (default) | nothing | no key and no token |
| **API key**, billed per use | `ANTHROPIC_API_KEY` | `apiKeySource` = `ANTHROPIC_API_KEY` |
| **Another endpoint**, an address with its own key or token | `ANTHROPIC_BASE_URL`, and `ANTHROPIC_API_KEY` or `ANTHROPIC_AUTH_TOKEN` | the same, or `tokenSource` = `ANTHROPIC_AUTH_TOKEN` |

* **Checked, not assumed.** Claude Code's answer to `initialize` names the sign-in or key it uses. The panel shows the matching choice beside
  "Claude", and a question is only sent when it matches the choice. (Claude Code does not report the address itself; that
  it is used was checked with a server on 127.0.0.1.)
* **Never one for another.** A reached limit, a lost sign-in, a refused key or an address that does not answer is said,
  and nothing else is tried. With a key or an endpoint Inkwell says so at the first refusal, or after four tries without an
  answer; Claude Code by itself would go on for minutes.
* **The key** is pasted once, kept in the Windows Credential Manager ("Inkwell: ..."), and read for each question. It goes
  into the environment of that `claude` only (with the Agent SDK: to the helper through its standard input). It is in no
  settings file, log, message or command line, and does not come back to the window. "Remove key" deletes it and ends every
  resting `claude` that has it; one that is answering ends after its answer.
* **An address** must be https, or http on this computer, without a name, password or query in it. It always needs its own
  key: with an address alone, Claude Code would send the user's subscription login there (seen with a made-up login). A kept
  key is only used with the address it was entered for.
* **Consent names the address** instead of Anthropic, and another address is asked about again. Rust checks that the address
  the user agreed to is the one in use.
* Not offered: Bedrock, Vertex, Foundry, a pasted `CLAUDE_CODE_OAUTH_TOKEN`, and model names of an endpoint's own. Claude Code
  may still contact Anthropic for things of its own (a connection to api.anthropic.com was seen in every mode); the
  question goes only to the address. Its transcript on this computer holds an endpoint's error messages word for word.

`the_real_claude_sends_an_endpoint_only_its_own_key` (ignored by default) runs the installed Claude Code in an empty profile
with a made-up login and key against a server on 127.0.0.1.

## Two ways to run it

"Claude settings" (the assistant's menu, or the command palette) offers **Claude Code**, the default, which starts the
user's `claude` directly, and **Claude Agent SDK**, which runs the same `claude` with the same sign-in through Anthropic's
SDK. The choice is `sdk` in `claude.json`. It applies from the next question: the conversation starts again the other way
with `--resume`, so it keeps its history.

The SDK needs a JavaScript runtime, so it lives in a program of its own, `inkwell-claude-helper.exe`
(`helper/claude/index.ts`, compiled with bun). It calls the SDK's `query()` with the user's own `claude` and hands its
messages on as JSON lines; `ai/claude/helper.rs` stands in for `proc.rs`. Finding and checking the program, the
environment, `mcp.json`, the gate, the cards, the tools and the mapping to `ChatEvent` are the same code for both.

* **Never a silent switch.** A helper that is missing, does not start, stops, or has not started Claude Code within 30 s
  is said so, with a button "Use Claude Code instead".
* **A helper that hangs.** Every `claude` the helper starts is also put in a Job object of its own by Inkwell, so stopping
  one question ends that `claude` at once without the helper. A helper that has not reported that end after 3 s is
  ended too; the other chats start again, with their history, at their next question.
* Status and the model list always ask `claude` directly.

What the SDK does by itself, and how the promises above are kept (each has a test in `ai/claude/tests.rs`):

* it can copy the user's login file (`sessionStore`): never used; the test locks a decoy login file and everything still works;
* it asks the model for a chat title in a second request, with the question and its excerpts in it (1,341 tokens in the check):
  a fixed `title` stops that;
* it puts the MCP token on the command line or needs Claude Code 2.1.326: it gets the private `mcp.json` instead;
* it adds four variables to the environment: `CLAUDE_AGENT_SDK_VERSION`, `CLAUDE_CODE_ENTRYPOINT`,
  `CLAUDE_CODE_SDK_READS_SESSION_STATE` and `BUN_ENABLE_CRASH_REPORTING` (`0`). Nothing else joins the allowlist;
* `canUseTool` denies whatever is not Inkwell's (directly: `--permission-prompts none`).

Look for more of this at every update of the SDK. Its version is pinned in `helper/claude/package.json`; change it there,
in `bun.lock` and in `third_party/THIRD-PARTY-NOTICES.txt` together.

**Shipping it.** `pnpm helper` builds it and `pnpm release` puts it in the installer (`src-tauri/tauri.release.conf.json`),
next to `inkwell.exe`. The SDK is not open source ("All rights reserved"), so neither it nor the built program is in this
repo; it comes from npm at build time and its notice is in the third-party notices. The copies of Claude Code the SDK
offers as optional packages are left out (`--omit=optional`). A development build looks for the helper next to its own
`inkwell.exe`: copy it to `src-tauri/target/debug`. To run every Claude test through it:
`INKWELL_CLAUDE_HELPER=<path> cargo test --lib ai::claude`.

Measured on 2026-12-26 with Claude Code 2.1.358, SDK 0.3.358, Haiku at medium effort, a two-page made-up contract, both ways in turn:

| | Claude Code | Claude Agent SDK |
|---|---|---|
| memory at rest, one chat (private) | 183 MB | 178 MB + 120 MB for the helper |
| memory at rest, five chats (private) | 924 MB | 902 MB + 117 MB |
| first word, new chat (5) | middle 1.85 s, 1.08 to 2.26 s | middle 1.70 s, 1.08 to 1.89 s |
| first word, follow-up (2) | 0.49 and 0.52 s | 0.54 and 0.59 s |

Older versions of Claude Code are not tried with this SDK.

## Deviations from the brief, for the record

* `ChatEvent::Reset` is new (see the table).
* `Status` gained `version`; `ai_status`, `ai_prepare` and `ai_ask` take an optional `provider`
  (default Codex); `ai_pick_claude_path`, `ai_claude_setup` and `ai_clear_claude_path` are new (the
  first draft had a webview-supplied `ai_set_claude_path`, removed after the security review); the
  managed state is `ai::Hub`, not `Assistant`.
* Editing keeps the Codex thread too (see above).
* No production Edit or Destructive tool exists on main yet, so the approval path is exercised with
  tools registered by the tests and the live check.

## Live check

Run by hand with `cargo test --lib ai::claude::tests::live -- --ignored --nocapture` against the
installed, signed-in **Claude Code 2.1.296** (plan `max`, `apiKeySource` none), on a short synthetic
contract (the provider only ever sees extracted text, never the file, so no user file was involved),
`add_note` being a test-only Edit tool in `Ask` mode:

| step | result | usage in the `result` event |
|---|---|---|
| question "When must the supplier deliver?" | streamed, cited `[1]`, 3.2 s (first token 2.4 s) | 2 in / 146 out tokens, 2906 cache-creation, 1 turn |
| tool call, Apply | card waited, ran, answer "added", 3.3 s | 4 in / 99 out, 5816 cache-read + 831 cache-creation, 2 turns |
| tool call, Reject | card waited, "no note was added" (the model saw the refusal), 4.0 s | 4 in / 172 out, 7018 cache-read + 412 cache-creation, 2 turns |
| cancel after the first delta | `Cancelled`, the same child still alive for the next question | — |

The CLI's own `initialize` answer listed 13 models (aliases `default`, `opus`, `fable`, `sonnet`,
`haiku`, plus pinned ids) with their effort levels; `claude-haiku-4-5-20251001` has none. The alias
`haiku` is shown by the CLI as **"Haiku 5.5"** (efforts low to max), so the new default reads
"Haiku 5.5 · Medium" in the picker. The child was started with `--autocompact 100k`: the CLI's
`--help` listed the flag, it was accepted, and all four steps above ran with it.
