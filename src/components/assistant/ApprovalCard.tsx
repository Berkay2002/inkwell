import type { Activity } from "../../lib/ai";

/** A change the assistant (or another app) wants to make and is waiting on: what and where, then Apply / Reject.
 *  The call is paused until one is pressed (or the turn is stopped, which rejects it). */
export function ApprovalCard({ a, decide, disabled }: { a: Activity; decide: (allow: boolean) => void; disabled?: boolean }) {
  return (
    <div className={`ax-approve ${a.class}`} role="group" aria-label="Change waiting for your approval">
      <div className="ax-approve-what">{a.label}</div>
      {a.detail && <div className="ax-approve-where">{a.detail}</div>}
      <div className="ax-row">
        <button className="ax-btn primary" disabled={disabled} onClick={() => decide(true)}>
          Apply
        </button>
        <button className="ax-btn" disabled={disabled} onClick={() => decide(false)}>
          Reject
        </button>
      </div>
    </div>
  );
}
