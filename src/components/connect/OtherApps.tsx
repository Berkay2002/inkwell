import { useEffect, useRef, useState } from "react";
import { useConnect, type Card, type Level, type OtherApp } from "../../lib/connect";
import { useActiveDoc, useStore } from "../../store";
import { ApprovalCard } from "../assistant/ApprovalCard";
import { Icon } from "../Icons";
import "./connect.css";

export const LEVELS: { id: Level; name: string; what: string }[] = [
  { id: "readOnly", name: "Read only", what: "It can read and search the document and show you pages." },
  { id: "ask", name: "Ask before each change", what: "It can also suggest changes. Each one waits until you press Apply." },
];

/** The other AI apps connected right now, by name, in the title bar; one press ends one. */
export function ConnectedApps() {
  const apps = useConnect((s) => s.apps);
  return apps.map((a) => (
    <span key={a.id} className="cn-chip">
      <span className="cn-dot" aria-hidden />
      <button className="cn-name" title={`${a.name} is connected to Inkwell`} onClick={() => useConnect.getState().openSettings(true)}>
        {a.name}
      </button>
      <button className="cn-x" title={`Disconnect ${a.name}`} aria-label={`Disconnect ${a.name}`} onClick={() => useConnect.getState().disconnect(a.id)}>
        <Icon name="close" size={12} />
      </button>
    </span>
  ));
}

/** What other apps wait for the user to say, one at a time, over whatever is on screen. Nothing here takes the
 *  focus: a key pressed while typing can never answer. */
export function AppQuestions() {
  const asking = useConnect((s) => s.apps).filter((a) => a.ask != null);
  const cards = useConnect((s) => s.cards);
  const more = asking.length + cards.length - 1;
  if (more < 0) return null;
  return (
    <div className="cn-stack" role="region" aria-label="Questions from other apps">
      {asking.length > 0 ? <AppConsent key={asking[0].ask} app={asking[0]} /> : <AppChange key={cards[0].a.id} card={cards[0]} />}
      {more > 0 && <p className="cn-more">{more === 1 ? "1 more question" : `${more} more questions`} after this one</p>}
    </div>
  );
}

/** Ready once the buttons of the card have been in sight for a moment, with nothing over them (and again after
 *  `what` it asks about changes): a click or the second half of a double click that was meant for what was there
 *  before must not answer it. */
function useReady(what: unknown) {
  const card = useRef<HTMLDivElement>(null);
  const [ready, setReady] = useState<{ what: unknown } | null>(null);
  useEffect(() => {
    let since = 0;
    const look = () => {
      const row = card.current?.querySelector(".ax-row");
      const r = row?.firstElementChild?.getBoundingClientRect();
      const seen = r && document.visibilityState === "visible" && row!.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2));
      since = seen ? since || performance.now() : 0;
      setReady((was) => (since && performance.now() - since >= 600 ? (was?.what === what && was ? was : { what }) : null));
    };
    const t = setInterval(look, 100);
    return () => clearInterval(t);
  }, [what]);
  return { card, ready: ready !== null && ready.what === what };
}

function AppConsent({ app }: { app: OtherApp }) {
  const doc = useActiveDoc();
  const [level, setLevel] = useState(app.level);
  const { answer } = useConnect.getState();
  const again = doc != null && app.refused.includes(doc.id);
  const { card, ready } = useReady(doc?.id);
  return (
    <div ref={card} className="ax-card cn-card" role="group" aria-label={`Permission for ${app.name}`}>
      <h3>{doc ? `Send this document to ${app.name}?` : `${app.name} wants to read a document`}</h3>
      {doc ? (
        <>
          <p>
            An app on this computer that calls itself {app.name} asks to read <strong>{doc.name}</strong>. What it reads goes to
            that app’s AI provider: Anthropic for Claude, OpenAI for Codex. This ends when you close the document or disconnect
            the app.
          </p>
          {app.docs.length > 0 && <p>What you choose here counts for every document you allowed this app.</p>}
          <LevelChoice name={`cn-level-${app.id}`} value={level} onChange={setLevel} />
        </>
      ) : (
        <p>Open the document you want to share, and Inkwell asks you about that one.</p>
      )}
      {again && <p className="cn-dim">You said no to this one earlier.</p>}
      <div className="ax-row">
        {doc && (
          <button className="ax-btn primary" disabled={!ready} onClick={() => answer(app, doc.id, level)}>
            Allow and continue
          </button>
        )}
        <button className="ax-btn" disabled={!ready} onClick={() => answer(app, doc?.id ?? null, null)}>
          Not now
        </button>
      </div>
    </div>
  );
}

function LevelChoice({ name, value, onChange }: { name: string; value: Level; onChange: (l: Level) => void }) {
  return (
    <fieldset className="cn-levels">
      <legend className="sr-only">What this app may do</legend>
      {LEVELS.map((l) => (
        <label key={l.id}>
          <input type="radio" name={name} checked={value === l.id} onChange={() => onChange(l.id)} />
          <span>
            {l.name}
            <small>{l.what}</small>
          </span>
        </label>
      ))}
    </fieldset>
  );
}

function AppChange({ card }: { card: Card }) {
  const doc = useStore((s) => s.docs[card.doc]);
  const front = useStore((s) => s.active === card.doc);
  const { card: box, ready } = useReady(card.a.id);
  return (
    <div ref={box} className="ax-card cn-card" role="group" aria-label={`${card.name} wants to change ${doc?.name ?? "a document"}`}>
      <h3>{card.name} wants to</h3>
      <ApprovalCard a={card.a} disabled={!ready} decide={(allow) => useConnect.getState().decide(card, allow)} />
      <p className="cn-in">
        In <strong>{doc?.name ?? "a closed document"}</strong>
        {doc && !front && (
          <button className="ax-btn small" onClick={() => useStore.getState().activate(card.doc)}>
            Show it
          </button>
        )}
      </p>
    </div>
  );
}
