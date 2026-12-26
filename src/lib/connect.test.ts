import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ChatEvent } from "./ai";

const invoke = vi.hoisted(() => vi.fn((..._: unknown[]) => Promise.resolve()));
const applyUi = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
vi.mock("./api", () => ({ pickSave: vi.fn() }));
vi.mock("./aiStore", () => ({ useAi: { getState: () => ({ applyUi }) } }));
const setUi = vi.hoisted(() => vi.fn());
vi.mock("../store", () => ({ useStore: { getState: () => ({ active: null, docs: {}, setUi }) } }));

import { onAppCall, useConnect } from "./connect";

const from = (id: string, state: "waiting" | "running" | "done" | "failed" | "rejected", cls: "read" | "edit" = "edit") =>
  onAppCall({
    app: 1,
    name: "Codex",
    doc: 7,
    event: { kind: "activity", id, tool: "t", class: cls, label: "Delete page 1", state, detail: null } as ChatEvent,
  });
const waiting = () => useConnect.getState().cards.map((c) => c.a.id);

describe("changes other apps ask for", () => {
  beforeEach(() => {
    invoke.mockClear();
    applyUi.mockClear();
    useConnect.setState({ cards: [] });
  });

  it("a card waits in the order asked and answers for its own call only", () => {
    from("app-1-1", "waiting");
    from("app-1-2", "waiting");
    expect(waiting()).toEqual(["app-1-1", "app-1-2"]);
    useConnect.getState().decide(useConnect.getState().cards[1], true);
    expect(invoke).toHaveBeenCalledWith("connect_decide", { app: 1, call: "app-1-2", allow: true });
  });

  it("a card goes when the call goes on or is refused, however that came about", () => {
    from("app-1-1", "waiting");
    from("app-1-2", "waiting");
    from("app-1-1", "running");
    from("app-1-2", "rejected");
    expect(waiting()).toEqual([]);
  });

  it("says so when a change the user applied did not happen", () => {
    from("x", "failed");
    expect(setUi).not.toHaveBeenCalled();
    from("y", "waiting");
    useConnect.getState().decide(useConnect.getState().cards[0], true);
    from("y", "failed");
    expect(setUi).toHaveBeenCalledTimes(1);
  });

  it("a change is a version in the history, reading is not", () => {
    from("a", "done", "read");
    expect(invoke).not.toHaveBeenCalled();
    from("b", "done");
    expect(invoke).toHaveBeenCalledWith("history_checkpoint", { doc: 7 });
  });

  it("the window follows a change made for another app", () => {
    const action = { type: "page", page: 2 } as never;
    onAppCall({ app: 1, name: "Codex", doc: 7, event: { kind: "ui", action } });
    expect(applyUi).toHaveBeenCalledWith(7, action);
  });
});
