import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { create } from "zustand";
import type { ChatEvent } from "./ai";
import { useAi } from "./aiStore";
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

interface ConnectStore extends ConnectState {
  load: () => Promise<void>;
  setEnabled: (on: boolean) => Promise<void>;
  /** The answer to `app`'s question about `doc` (the document the question names); no level is a no. */
  answer: (app: OtherApp, doc: number | null, level: Level | null) => void;
  disconnect: (app: number) => void;
}

export const useConnect = create<ConnectStore>((set, get) => ({
  enabled: false,
  error: null,
  apps: [],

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
  disconnect: (app) => void invoke("connect_end", { app }),
}));

/** Which document and page is in front: what "the PDF I have open" means to another app. */
function tellView() {
  const { active, docs } = useStore.getState();
  void invoke("connect_view", { doc: active, page: active != null ? (docs[active]?.currentPage ?? 0) : 0 });
}

export function onAppCall({ doc, event }: AppCall) {
  if (event.kind === "ui") useAi.getState().applyUi(doc, event.action);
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
