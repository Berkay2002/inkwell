import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { create } from "zustand";
import type { Activity, ChatEvent } from "./ai";
import { useAi } from "./aiStore";
import { pickSave } from "./api";
import { historyCheckpoint } from "./history";
import { useStore } from "../store";

/** What another app may do in a document it was allowed (`src-tauri/src/ai/connect`). */
export type Level = "readOnly" | "ask";

/** Another AI app connected to this Inkwell right now. The name is what it calls itself. */
export interface OtherApp {
  id: number;
  name: string;
  level: Level;
  /** ms since the epoch; null until it used a tool. */
  lastUsed: number | null;
  /** The open documents the user allowed it. */
  docs: number[];
  /** The consent question it waits on. */
  ask: number | null;
  refused: number[];
}

interface ConnectState {
  enabled: boolean;
  error: string | null;
  apps: OtherApp[];
}

/** One step of a call another app made, as the gate reports it. */
export interface AppCall {
  app: number;
  name: string;
  doc: number;
  event: ChatEvent;
}

/** A change another app wants to make, waiting for Apply or Reject. */
export type Card = Omit<AppCall, "event"> & { a: Activity };

interface ConnectStore extends ConnectState {
  cards: Card[];
  /** The settings page, "Use Inkwell from other apps". */
  settingsOpen: boolean;
  /** This Inkwell's program file; other apps start it. */
  exe: string | null;
  load: () => Promise<void>;
  setEnabled: (on: boolean) => Promise<void>;
  /** The answer to `app`'s question about `doc` (the document the question names); no level is a no. */
  answer: (app: OtherApp, doc: number | null, level: Level | null) => void;
  /** Apply or Reject. */
  decide: (card: Card, allow: boolean) => void;
  disconnect: (app: number) => void;
  setLevel: (app: number, level: Level) => void;
  openSettings: (open: boolean) => void;
  /** Saves the extension for Claude Desktop where the user says; false when they cancel. */
  saveExtension: () => Promise<boolean>;
}

/** Calls the user pressed Apply on: when one fails after all, they are told, not only the app. */
const applied = new Set<string>();

export const useConnect = create<ConnectStore>((set, get) => ({
  enabled: false,
  error: null,
  apps: [],
  cards: [],
  settingsOpen: false,
  exe: null,

  load: async () => {
    const was = get().enabled;
    set(await invoke<ConnectState>("connect_state"));
    if (get().enabled && !was) tellView();
  },
  setEnabled: async (on) => {
    const error = await invoke<void>("connect_enable", { on }).then(() => null, String);
    await get().load();
    if (error) set({ error });
  },
  answer: (app, doc, level) => {
    if (app.ask != null) void invoke("connect_answer", { app: app.id, ask: app.ask, doc, level });
  },
  // the card goes when the gate says what became of the call
  decide: ({ app, a }, allow) => {
    if (allow) applied.add(a.id);
    void invoke("connect_decide", { app, call: a.id, allow });
  },
  disconnect: (app) => void invoke("connect_end", { app }),
  setLevel: (app, level) => void invoke("connect_level", { app, level }),
  openSettings: (settingsOpen) => {
    set({ settingsOpen });
    if (settingsOpen && get().exe == null) invoke<string>("connect_exe").then((exe) => set({ exe }), (e) => set({ error: String(e) }));
  },
  saveExtension: async () => {
    const to = await pickSave("Inkwell.mcpb", {}, "mcpb");
    if (!to) return false;
    await invoke("connect_save_extension", { to: to.token });
    return true;
  },
}));

/** Which document and page is in front: what "the PDF I have open" means to another app. */
function tellView() {
  const { active, docs } = useStore.getState();
  void invoke("connect_view", { doc: active, page: active != null ? (docs[active]?.currentPage ?? 0) : 0 });
}

export function onAppCall({ event, ...call }: AppCall) {
  if (event.kind === "ui") useAi.getState().applyUi(call.doc, event.action);
  if (event.kind !== "activity") return;
  const { kind: _, ...a } = event;
  useConnect.setState((s) => {
    const cards = s.cards.filter((c) => c.a.id !== a.id);
    return { cards: a.state === "waiting" ? [...cards, { ...call, a }] : cards };
  });
  if (a.state === "failed" && applied.has(a.id)) useStore.getState().setUi({ error: a.detail });
  if (a.state !== "waiting" && a.state !== "running") applied.delete(a.id);
  if (a.class !== "read" && a.state === "done") void historyCheckpoint(call.doc).catch(() => {});
}

/** Follows the backend and the document in front, for the life of the window. */
export function wireConnect(): () => void {
  const st = useConnect.getState();
  void st.load();
  const offs = [
    listen("connect-changed", () => void st.load()),
    listen<AppCall>("connect-call", (e) => onAppCall(e.payload)),
  ];
  const off = useStore.subscribe((s, prev) => {
    if (!useConnect.getState().enabled) return;
    const page = (x: typeof s) => (x.active != null ? x.docs[x.active]?.currentPage : null);
    if (s.active !== prev.active || page(s) !== page(prev)) tellView();
  });
  return () => {
    off();
    for (const o of offs) void o.then((u) => u());
  };
}
