import { useEffect, useState } from "react";
import { useConnect, type Level, type OtherApp } from "../../lib/connect";
import { useStore } from "../../store";
import { CopyButton } from "../assistant/parts";
import "../comments/stamps.css";
import "../history/history.css";
import { Icon } from "../Icons";
import "./connect.css";
import { LEVELS } from "./OtherApps";

const act = () => useConnect.getState();

/** The settings page "Use Inkwell from other apps": the switch, how each app is set up, and who is connected now. */
export function ConnectSheet() {
  const open = useConnect((s) => s.settingsOpen);
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      act().openSettings(false);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [open]);
  if (!open) return null;
  return <Sheet />;
}

function Sheet() {
  const enabled = useConnect((s) => s.enabled);
  const error = useConnect((s) => s.error);
  const apps = useConnect((s) => s.apps);
  return (
    <div className="scrim st-scrim" onMouseDown={() => act().openSettings(false)}>
      <section className="st-sheet cn-sheet" role="dialog" aria-label="Use Inkwell from other apps" onMouseDown={(e) => e.stopPropagation()}>
        <header className="st-head">
          <span className="st-title">Use Inkwell from other apps</span>
          <span className="grow" />
          <button className="ax-icon" title="Close" aria-label="Close" onClick={() => act().openSettings(false)}>
            <Icon name="close" size={14} />
          </button>
        </header>
        <div className="st-body cn-body">
          <label className="hx-switch-row compact cn-switch">
            <input type="checkbox" role="switch" checked={enabled} autoFocus onChange={(e) => void act().setEnabled(e.target.checked)} />
            <span className="hx-switch" aria-hidden />
            <span>
              <strong>Let AI apps on this computer work in your open PDFs</strong>
              <small>
                Claude Desktop, Claude Code and Codex can read a document and suggest changes. Nothing is shared until you allow a
                document, and every change waits for you.
              </small>
            </span>
          </label>
          {error && (
            <p className="cn-error" role="alert">
              {error}
            </p>
          )}
          {enabled && (
            <>
              <Setup apps={apps} />
              <h3 className="st-cat">Connected now</h3>
              {apps.length === 0 ? (
                <p className="cn-none">No app is connected. One shows up here, and at the top of the window, as soon as it starts using Inkwell.</p>
              ) : (
                <ul className="cn-apps">
                  {apps.map((a) => (
                    <AppRow key={a.id} app={a} />
                  ))}
                </ul>
              )}
            </>
          )}
        </div>
      </section>
    </div>
  );
}

type Pick = "Claude Desktop" | "Claude Code" | "Codex";
const PICKS: Pick[] = ["Claude Desktop", "Claude Code", "Codex"];

function Setup({ apps }: { apps: OtherApp[] }) {
  const [pick, setPick] = useState<Pick>("Claude Desktop");
  const exe = useConnect((s) => s.exe) ?? "inkwell.exe";
  const here = apps.some((a) => a.name === pick);
  return (
    <>
      <h3 className="st-cat">Set up an app</h3>
      <div className="ax-seg cn-seg" role="radiogroup" aria-label="Which app">
        {PICKS.map((p) => (
          <button key={p} role="radio" aria-checked={p === pick} className={p === pick ? "on" : ""} onClick={() => setPick(p)}>
            {p}
          </button>
        ))}
      </div>
      <ol className="cn-steps">
        {pick === "Claude Desktop" ? (
          <DesktopSteps exe={exe} />
        ) : (
          <li>
            Run this once in a terminal.
            <Command text={`${pick === "Codex" ? "codex" : "claude"} mcp add inkwell -- "${exe}" --mcp`} />
            {pick === "Codex" && <small>The Codex app, its command line and its editor extension share this one setup.</small>}
          </li>
        )}
        <li>
          Open a PDF in Inkwell and start a new chat in {pick}. Ask something like “What does the PDF I have open in Inkwell say?”
        </li>
      </ol>
      <p className={here ? "cn-state on" : "cn-state"} role="status">
        <span className="cn-dot" aria-hidden />
        {here ? `An app that calls itself ${pick} is connected.` : `${pick} is not connected yet.`}
      </p>
    </>
  );
}

function DesktopSteps({ exe }: { exe: string }) {
  const [said, setSaid] = useState<string | null>(null);
  const config = JSON.stringify({ mcpServers: { inkwell: { command: exe, args: ["--mcp"] } } }, null, 2);
  return (
    <>
      <li>
        Save the Inkwell extension.
        <div className="ax-row cn-act">
          <button
            className="ax-btn small"
            onClick={() =>
              void act()
                .saveExtension()
                .then((ok) => ok && setSaid("Saved."), (e) => setSaid(String(e)))
            }
          >
            Save extension…
          </button>
          {said && <small role="status">{said}</small>}
        </div>
      </li>
      <li>
        In Claude Desktop, open Settings, then Extensions, and drag the file in. Press Install.
        <details>
          <summary>Set it up by hand instead</summary>
          <small>Add this to claude_desktop_config.json (Settings, Developer, Edit config), then restart Claude Desktop.</small>
          <Command text={config} />
        </details>
      </li>
    </>
  );
}

function Command({ text }: { text: string }) {
  return (
    <div className="cn-cmd">
      <pre>{text}</pre>
      <CopyButton text={text} label="Copy" />
    </div>
  );
}

function AppRow({ app }: { app: OtherApp }) {
  const docs = useStore((s) => s.docs);
  const names = app.docs.map((d) => docs[d]?.name).filter(Boolean);
  const used = app.lastUsed ? `last used ${new Date(app.lastUsed).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}` : "not used yet";
  return (
    <li className="cn-app">
      <span className="cn-dot" aria-hidden />
      <div className="cn-who">
        <strong>{app.name}</strong>
        <small>
          {names.length ? `Can read ${names.join(", ")}` : "No document allowed"}, {used}
        </small>
      </div>
      <select className="cn-pick" aria-label={`What ${app.name} may do`} value={app.level} onChange={(e) => act().setLevel(app.id, e.target.value as Level)}>
        {LEVELS.map((l) => (
          <option key={l.id} value={l.id}>
            {l.name}
          </option>
        ))}
      </select>
      <button className="ax-btn small" onClick={() => act().disconnect(app.id)}>
        Disconnect
      </button>
    </li>
  );
}
