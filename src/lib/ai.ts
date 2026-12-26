import { Channel, invoke } from "@tauri-apps/api/core";
import type { EditState } from "./api";

export type Rect4 = [number, number, number, number];

export interface ModelInfo {
  id: string;
  name: string;
  efforts: string[];
  defaultEffort: string | null;
  isDefault: boolean;
}

/** Which CLI answers: Codex (ChatGPT subscription) or Claude Code (Claude subscription). */
export type ProviderId = "codex" | "claude";
export const PROVIDERS: ProviderId[] = ["codex", "claude"];
export const PROVIDER_NAMES: Record<ProviderId, string> = { codex: "Codex", claude: "Claude" };

export interface AiStatus {
  installed: boolean;
  loggedIn: boolean;
  account: string | null;
  plan: string | null;
  models: ModelInfo[];
  error: string | null;
  /** The CLI's own version, when it said. */
  version?: string | null;
  /** What `error` is about, as in the chat's `error` event. */
  hint?: string | null;
  /** What the user chose, once Claude Code reports the sign-in or key that goes with it. */
  runsOn?: RunsOn | null;
}

export interface Prepared {
  pages: number;
  chars: number;
  enough: boolean;
}

export interface Citation {
  /** The number in the answer's [n] marker. */
  n: number;
  /** 0-based; null when the model gave nothing usable. */
  page: number | null;
  /** Line boxes in unrotated page points; empty = jump to the page only. */
  rects: Rect4[];
  quote: string;
  chunk: string | null;
  exact: boolean;
}

export type Task =
  | { kind: "ask"; question: string }
  | { kind: "summarizeDocument" }
  | { kind: "summarizePage"; page: number }
  | { kind: "selection"; action: "explain" | "rewrite" | "summarize"; text: string; page: number; style?: string };

/** What the assistant may change without asking (see `src-tauri/src/ai/tools.rs`). */
export type Permissions = "ask" | "auto" | "full";
export const PERMISSIONS: Permissions[] = ["ask", "auto", "full"];

export interface AskRequest {
  task: Task;
  name: string;
  model?: string | null;
  effort?: string | null;
  currentPage?: number | null;
  /** The text selected in the viewer, 0-based page. */
  selection?: { text: string; page: number } | null;
  permissions?: Permissions;
  /** The address the user agreed to send this document to, when that is not Anthropic. */
  endpoint?: string | null;
}

/** One tool call of a turn, at its latest step. `waiting` is a card needing Apply / Reject. */
export interface Activity {
  id: string;
  tool: string;
  /** `permanent` cannot be taken back from the saved file (a redaction) and asks in every mode. */
  class: "read" | "edit" | "destructive" | "permanent";
  /** What and where, ready to show ("Searched “Ciri”", "Deleted page 4"). */
  label: string;
  state: "waiting" | "running" | "done" | "failed" | "rejected";
  detail: string | null;
}

/** The report of a redaction the assistant applied (the Redact rail opens on it). */
export interface RedactReport {
  marks: number;
  sanitize: Record<string, unknown>;
  verify: { leaks: { needle: string; place: string; critical: boolean }[] };
}

/** The model moved the user's view, or changed the document. */
export type UiAction =
  | { type: "goTo"; page: number }
  | { type: "show"; page: number; rects: Rect4[]; quote: string }
  /** The assistant changed the document: this is its new generation (pages, undo label, marks). */
  | { type: "edited"; state: EditState; redacted: RedactReport | null }
  /** The assistant made a new file next to the document (compress, export, convert, create): the message offers
   *  to open it. `token` is the open token the backend minted for `path`. */
  | ({ type: "file" } & FileOffer)
  /** Open one of the app's tools (`toolItems` ids) for what the assistant may not do itself. */
  | { type: "openTool"; tool: string };

/** A file the assistant made, offered under its answer as "Open <name>". */
export interface FileOffer {
  name: string;
  path: string;
  token: string;
}

export type ChatEvent =
  | { kind: "status"; phase: "reading" | "connecting" | "thinking" }
  | { kind: "delta"; text: string }
  /** What was streamed so far was a preamble before a tool call, not the answer: start the text again. */
  | { kind: "reset" }
  | ({ kind: "activity" } & Activity)
  | { kind: "ui"; action: UiAction }
  | {
      kind: "done";
      answer: string;
      citations: Citation[];
      firstTokenMs: number | null;
      totalMs: number;
      prepMs: number;
      chunksSent: number;
      chunksTotal: number;
    }
  | { kind: "error"; message: string; hint: string | null }
  | { kind: "cancelled" };

export const aiStatus = (provider: ProviderId) => invoke<AiStatus>("ai_status", { provider });
export const aiPrepare = (doc: number, provider: ProviderId) => invoke<Prepared>("ai_prepare", { doc, provider });
/** Native file dialog for `claude`; Rust vets the file and keeps it. Resolves to the path, or null when closed. */
export const aiPickClaudePath = () => invoke<string | null>("ai_pick_claude_path");
/** What Claude runs on: the user's subscription, their API key, or an endpoint of their choice. */
export type RunsOn = "subscription" | "key" | "endpoint";

/** The Claude settings, kept by Rust; the keys themselves never come back. */
export interface ClaudeSetup {
  /** The `claude` picked earlier (null: Inkwell finds it itself). */
  path: string | null;
  /** Through the Claude Agent SDK instead of directly. */
  sdk: boolean;
  runsOn: RunsOn;
  /** `token`: its key is sent as a bearer token. */
  endpoint: { address: string; token: boolean } | null;
  hasKey: boolean;
  hasEndpointKey: boolean;
}

/** The address Claude's requests go to instead of Anthropic, if the user chose one. */
export const endpointOf = (c: ClaudeSetup | null) => (c?.runsOn === "endpoint" ? (c.endpoint?.address ?? null) : null);

/** What Claude Code reports, in words: which sign-in or key it uses. It does not report an address. */
export const runsOnReport = (r: RunsOn, c: ClaudeSetup | null) =>
  r === "subscription" ? "runs on your subscription" : r === "key" ? "uses your API key" : `uses the key for ${c?.endpoint?.address ?? "your endpoint"}`;
export const aiClaudeSetup = () => invoke<ClaudeSetup>("ai_claude_setup");
export const aiClaudeRunOn = (runsOn: RunsOn) => invoke<void>("ai_claude_run_on", { runsOn });
export const aiClaudeUseKey = (key: string) => invoke<void>("ai_claude_use_key", { key });
/** Without `key`: the one kept for this same address. */
export const aiClaudeUseEndpoint = (address: string, token: boolean, key: string | null) =>
  invoke<void>("ai_claude_use_endpoint", { address, token, key });
export const aiClaudeRemoveKey = (of: RunsOn) => invoke<void>("ai_claude_remove_key", { of });
export const aiClaudeUseSdk = (on: boolean) => invoke<void>("ai_claude_use_sdk", { on });
export const aiClearClaudePath = () => invoke<void>("ai_clear_claude_path");
export const aiCancel = (doc: number) => invoke<void>("ai_cancel", { doc });
export const aiClose = (doc: number) => invoke<void>("ai_close", { doc });
/** The mode changed while a turn runs: its very next tool call is checked against it. */
export const aiSetPermissions = (doc: number, mode: Permissions) => invoke<void>("ai_set_permissions", { doc, mode });
/** The user's Apply (true) or Reject (false) on a waiting tool call. */
export const aiToolDecision = (doc: number, callId: string, allow: boolean) =>
  invoke<void>("ai_tool_decision", { doc, callId, allow });

/** Starts a question; every event of the answer arrives through `onEvent`. */
export function aiAsk(doc: number, req: AskRequest, provider: ProviderId, onEvent: (e: ChatEvent) => void) {
  const ch = new Channel<ChatEvent>();
  ch.onmessage = onEvent;
  return invoke<void>("ai_ask", { doc, req, provider, onEvent: ch });
}

// ---- settings kept on this machine (never chats) ---------------------------------------------

export type AiMode = "docked" | "floating" | "bar";
export const MODES: AiMode[] = ["docked", "floating", "bar"];
export const MODE_NAMES: Record<AiMode, string> = { docked: "Docked", floating: "Floating", bar: "Command bar" };

export interface Geo {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface AiSettings {
  /** The provider a document without its own choice uses (the last one picked). */
  provider: ProviderId;
  /** Model and effort chosen for Codex; Claude's are `claudeModel` / `claudeEffort`. */
  model: string | null;
  effort: string;
  claudeModel: string | null;
  claudeEffort: string | null;
  /** Agreed to send document text to OpenAI (Codex) / to Anthropic (Claude): each is asked once. */
  consent: boolean;
  claudeConsent: boolean;
  /** The other address the user agreed to send document text to; another one is asked about again. */
  claudeEndpointConsent: string | null;
  hideSources: boolean;
  /** Docked width in px. */
  width: number;
  mode: AiMode;
  /** Floating sheet position and size; null until the user moves it. */
  float: Geo | null;
  /** ask: every change waits for Apply; auto: edits run, destructive ones ask; full: all run. */
  permissions: Permissions;
}

const KEY = "inkwell.ai";
const DEFAULTS: AiSettings = {
  provider: "codex",
  model: null,
  effort: "low",
  // Claude starts on the small, quick model; a choice made in the picker is kept
  claudeModel: "haiku",
  claudeEffort: "medium",
  consent: false,
  claudeConsent: false,
  claudeEndpointConsent: null,
  hideSources: false,
  width: 400,
  mode: "docked",
  float: null,
  permissions: "ask",
};

export function loadSettings(): AiSettings {
  try {
    const s: AiSettings & { claudePath?: unknown } = { ...DEFAULTS, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
    // a path to claude used to live here; Rust keeps the picked file now and never reads this
    delete s.claudePath;
    return {
      ...s,
      // null was "never chosen" before the defaults existed: the picker only ever stores an id
      claudeModel: s.claudeModel ?? DEFAULTS.claudeModel,
      claudeEffort: s.claudeEffort ?? DEFAULTS.claudeEffort,
      provider: PROVIDERS.includes(s.provider) ? s.provider : "codex",
      mode: MODES.includes(s.mode) ? s.mode : "docked",
      permissions: PERMISSIONS.includes(s.permissions) ? s.permissions : "ask",
    };
  } catch {
    return DEFAULTS;
  }
}

export function saveSettings(s: AiSettings) {
  localStorage.setItem(KEY, JSON.stringify(s));
}
