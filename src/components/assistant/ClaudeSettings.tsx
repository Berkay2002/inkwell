import { type FormEvent, type ReactNode, useState } from "react";
import { type RunsOn, runsOnLabel } from "../../lib/ai";
import { useAi } from "../../lib/aiStore";
import "../comments/stamps.css";
import "../connect/connect.css";
import { Icon } from "../Icons";
import { useEscape } from "../OrganizePlus";

const close = () => useAi.getState().openClaudeSettings(false);

/** The settings page "Claude settings": how Inkwell runs the user's Claude Code, and what that runs on. */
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
          <Account />
        </div>
      </section>
    </div>
  );
}

function Choice({ group, on, pick, name, what, children }: { group: string; on: boolean; pick: () => void; name: string; what: string; children?: ReactNode }) {
  return (
    <div>
      <label>
        <input type="radio" name={group} checked={on} onChange={pick} />
        <span>
          {name}
          <small>{what}</small>
        </span>
      </label>
      {on && children}
    </div>
  );
}

function Problem({ text }: { text: string | null }) {
  return text ? (
    <p className="cn-error" role="alert">
      {text}
    </p>
  ) : null;
}

function Way() {
  const sdk = useAi((s) => s.claude?.sdk ?? false);
  const [error, setError] = useState<string | null>(null);
  const pick = (on: boolean) => () => void useAi.getState().useClaudeSdk(on).then(setError);
  return (
    <>
      <h3 className="st-cat">Run Claude through</h3>
      <fieldset className="cn-levels">
        <legend className="sr-only">Run Claude through</legend>
        <Choice group="claude-way" on={!sdk} pick={pick(false)} name="Claude Code (default)" what="Inkwell starts the Claude Code on your computer directly." />
        <Choice
          group="claude-way"
          on={sdk}
          pick={pick(true)}
          name="Claude Agent SDK"
          what="The same Claude Code program and the same sign-in, with a small helper between them that uses about 120 MB more memory."
        />
      </fieldset>
      <small>A change applies from your next question. Open chats keep their history.</small>
      <Problem text={error} />
    </>
  );
}

function Account() {
  const setup = useAi((s) => s.claude);
  const status = useAi((s) => s.statuses.claude);
  // a choice that still needs its key is shown before it is in use
  const [shown, setShown] = useState<RunsOn | null>(null);
  const [error, setError] = useState<string | null>(null);
  if (!setup) return null;
  const at = shown ?? setup.runsOn;
  const run = (change: Promise<string | null>) =>
    change.then((why) => {
      setError(why);
      if (!why) setShown(null);
      return !why;
    });
  const pick = (to: RunsOn) => () => {
    setError(null);
    const ready = to === "subscription" || (to === "key" ? setup.hasKey : setup.hasEndpointKey);
    if (ready) void run(useAi.getState().runClaudeOn(to));
    else setShown(to);
  };
  const st = useAi.getState();
  const reported = typeof status === "object" ? status : null;
  return (
    <>
      <h3 className="st-cat">Claude runs on</h3>
      <fieldset className="cn-levels">
        <legend className="sr-only">Claude runs on</legend>
        <Choice
          group="claude-on"
          on={at === "subscription"}
          pick={pick("subscription")}
          name="Your Claude subscription (default)"
          what="The plan you are signed in to in Claude Code. An API key that is set on this computer is not used."
        />
        <Choice group="claude-on" on={at === "key"} pick={pick("key")} name="API key" what="Billed per use to the key’s owner, not to your subscription.">
          <KeyForm kept={setup.hasKey} error={error} save={(key) => run(st.useClaudeKey(key))} remove={() => run(st.removeClaudeKey("key"))} />
        </Choice>
        <Choice
          group="claude-on"
          on={at === "endpoint"}
          pick={pick("endpoint")}
          name="Another endpoint"
          what="Your questions and the text of the document go to an address you choose, not to Anthropic."
        >
          <EndpointForm
            address={setup.endpoint?.address ?? ""}
            token={setup.endpoint?.token ?? false}
            kept={setup.hasEndpointKey}
            error={error}
            save={(address, token, key) => run(st.useClaudeEndpoint(address, token, key))}
            remove={() => run(st.removeClaudeKey("endpoint"))}
          />
        </Choice>
      </fieldset>
      {at === "subscription" && <Problem text={error} />}
      <p className={reported?.runsOn ? "cn-state on" : "cn-state"} role="status">
        <span className="cn-dot" aria-hidden />
        {at !== setup.runsOn
          ? "Not in use until you save its key."
          : reported?.runsOn
            ? `Claude Code reports that it runs on ${runsOnLabel(reported.runsOn, setup)}.`
            : (reported?.error ??
              (status === "loading"
                ? "Asking Claude Code…"
                : reported?.installed && !reported.loggedIn
                  ? "Claude Code is not signed in. Run `claude login` in a terminal."
                  : "Claude Code has not said yet what it runs on."))}
      </p>
    </>
  );
}

function KeyField({ label, value, set, kept }: { label: string; value: string; set: (v: string) => void; kept: boolean }) {
  return (
    <label className="cl-field">
      {label}
      <input
        type="password"
        autoComplete="off"
        spellCheck={false}
        value={value}
        placeholder={kept ? "Saved. Paste another to replace it" : "Paste it here"}
        onChange={(e) => set(e.target.value)}
      />
    </label>
  );
}

function Buttons({ kept, can, error, remove }: { kept: boolean; can: boolean; error: string | null; remove: () => void }) {
  return (
    <div>
      <Problem text={error} />
      <div className="ax-row">
        <button type="submit" className="ax-btn small primary" disabled={!can}>
          Save and use
        </button>
        {kept && (
          <button type="button" className="ax-btn small" onClick={remove}>
            Remove key
          </button>
        )}
        <small>Kept in the Windows Credential Manager.</small>
      </div>
    </div>
  );
}

function KeyForm({ kept, error, save, remove }: { kept: boolean; error: string | null; save: (key: string) => Promise<boolean>; remove: () => void }) {
  const [key, setKey] = useState("");
  const submit = (e: FormEvent) => {
    e.preventDefault();
    void save(key).then((ok) => ok && setKey(""));
  };
  return (
    <form className="cl-form" onSubmit={submit}>
      <KeyField label="API key" value={key} set={setKey} kept={kept} />
      <Buttons kept={kept} can={key.trim() !== ""} error={error} remove={remove} />
    </form>
  );
}

function EndpointForm(p: {
  address: string;
  token: boolean;
  kept: boolean;
  error: string | null;
  save: (address: string, token: boolean, key: string | null) => Promise<boolean>;
  remove: () => void;
}) {
  const [address, setAddress] = useState(p.address);
  const [token, setToken] = useState(p.token);
  const [key, setKey] = useState("");
  // the kept key belongs to the address it was saved with
  const kept = p.kept && address.trim() === p.address;
  const submit = (e: FormEvent) => {
    e.preventDefault();
    void p.save(address, token, key.trim() || null).then((ok) => ok && setKey(""));
  };
  return (
    <form className="cl-form" onSubmit={submit}>
      <div className="cl-pair">
        <label className="cl-field">
          Address
          <input type="text" autoComplete="off" spellCheck={false} value={address} placeholder="https://" onChange={(e) => setAddress(e.target.value)} />
        </label>
        <label className="cl-field">
          How its key is sent
          <select value={token ? "token" : "key"} onChange={(e) => setToken(e.target.value === "token")}>
            <option value="key">API key (x-api-key)</option>
            <option value="token">Token (Authorization: Bearer)</option>
          </select>
        </label>
      </div>
      <KeyField label="Its key or token" value={key} set={setKey} kept={kept} />
      <Buttons kept={p.kept} can={address.trim() !== "" && (kept || key.trim() !== "")} error={p.error} remove={p.remove} />
    </form>
  );
}
