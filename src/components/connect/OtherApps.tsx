import { useConnect, type OtherApp } from "../../lib/connect";
import { useActiveDoc } from "../../store";
import { Icon } from "../Icons";
import "./connect.css";

/** The other AI apps connected right now, by name, in the title bar; one press ends one. */
export function ConnectedApps() {
  const apps = useConnect((s) => s.apps);
  return apps.map((a) => (
    <span key={a.id} className="cn-chip" title={`${a.name} is connected to Inkwell`}>
      <span className="cn-dot" aria-hidden />
      <span className="cn-name">{a.name}</span>
      <button title={`Disconnect ${a.name}`} aria-label={`Disconnect ${a.name}`} onClick={() => useConnect.getState().disconnect(a.id)}>
        <Icon name="close" size={12} />
      </button>
    </span>
  ));
}

/** What other apps wait for the user to say, over whatever is on screen. Nothing here takes the focus: a key
 *  pressed while typing can never answer. */
export function AppQuestions() {
  const asking = useConnect((s) => s.apps).filter((a) => a.ask != null);
  if (asking.length === 0) return null;
  return (
    <div className="cn-stack" role="region" aria-label="Questions from other apps">
      {asking.map((a) => (
        <AppConsent key={a.ask} app={a} />
      ))}
    </div>
  );
}

function AppConsent({ app }: { app: OtherApp }) {
  const doc = useActiveDoc();
  const { answer } = useConnect.getState();
  const again = doc != null && app.refused.includes(doc.id);
  return (
    <div className="ax-card cn-card" role="group" aria-label={`Permission for ${app.name}`}>
      <h3>{doc ? `Send this document to ${app.name}?` : `${app.name} wants to read a document`}</h3>
      {doc ? (
        <p>
          An app on this computer that calls itself {app.name} asks to read <strong>{doc.name}</strong>. What it reads goes to
          that app’s AI provider: Anthropic for Claude, OpenAI for Codex. This ends when you close the document or disconnect
          the app.
        </p>
      ) : (
        <p>Open the document you want to share, and Inkwell asks you about that one.</p>
      )}
      {again && <p className="dim">You said no to this one earlier.</p>}
      <div className="ax-row">
        {doc && (
          <button className="ax-btn primary" onClick={() => answer(app, doc.id, "readOnly")}>
            Allow and continue
          </button>
        )}
        <button className="ax-btn" onClick={() => answer(app, doc?.id ?? null, null)}>
          Not now
        </button>
      </div>
    </div>
  );
}
