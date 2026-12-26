import { useState } from "react";
import { useAi } from "../../lib/aiStore";
import "../comments/stamps.css";
import "../connect/connect.css";
import { Icon } from "../Icons";
import { useEscape } from "../OrganizePlus";

const close = () => useAi.getState().openClaudeSettings(false);

/** The settings page "Claude settings": how Inkwell runs the user's Claude Code. */
export function ClaudeSettings() {
  const open = useAi((s) => s.claudeSettings);
  useEscape(open, close);
  if (!open) return null;
  return (
    <div className="scrim st-scrim" onMouseDown={close}>
      <section className="st-sheet cn-sheet" role="dialog" aria-label="Claude settings" onMouseDown={(e) => e.stopPropagation()}>
        <header className="st-head">
          <span className="st-title">Claude settings</span>
          <span className="grow" />
          <button className="ax-icon" title="Close" aria-label="Close" onClick={close}>
            <Icon name="close" size={14} />
          </button>
        </header>
        <div className="st-body cn-body">
          <Way />
        </div>
      </section>
    </div>
  );
}

function Way() {
  const sdk = useAi((s) => s.claude?.sdk ?? false);
  const [error, setError] = useState<string | null>(null);
  const pick = (on: boolean) => void useAi.getState().useClaudeSdk(on).then(setError);
  return (
    <>
      <h3 className="st-cat">Run Claude through</h3>
      <fieldset className="cn-levels">
        <legend className="sr-only">Run Claude through</legend>
        <label>
          <input type="radio" name="claude-way" autoFocus checked={!sdk} onChange={() => pick(false)} />
          <span>
            Claude Code (default)
            <small>Inkwell starts the Claude Code on your computer directly.</small>
          </span>
        </label>
        <label>
          <input type="radio" name="claude-way" checked={sdk} onChange={() => pick(true)} />
          <span>
            Claude Agent SDK
            <small>The same Claude Code program and the same sign-in, with a small helper between them that uses about 120 MB more memory.</small>
          </span>
        </label>
      </fieldset>
      <small>A change applies from your next question. Open chats keep their history.</small>
      {error && (
        <p className="cn-error" role="alert">
          {error}
        </p>
      )}
    </>
  );
}
