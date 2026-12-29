import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type Props = { hasMail: boolean; hasCalendar: boolean; refresh: () => void };

export function GoogleSetup({ hasMail, hasCalendar, refresh }: Props) {
  const [mail, setMail] = useState(true);
  const [calendar, setCalendar] = useState(true);
  const [cloud, setCloud] = useState(false);
  const [busy, setBusy] = useState(false);
  const [report, setReport] = useState("");
  const [saved, setSaved] = useState<boolean | null>(null);
  const [editing, setEditing] = useState(false);
  const [secret, setSecret] = useState("");
  const gmail = mail && !hasMail;
  const events = calendar && !hasCalendar;

  async function checkSecret() {
    setReport("");
    try {
      setSaved(await invoke<boolean>("google_has_client_secret"));
    } catch (error) {
      setReport(String(error));
    }
  }

  useEffect(() => { void checkSecret(); }, []);

  async function updateSecret(remove: boolean) {
    setBusy(true);
    setReport("");
    try {
      if (remove) await invoke("google_clear_client_secret");
      else await invoke("google_save_client_secret", { secret: secret.trim() });
      setSaved(!remove);
      setEditing(false);
    } catch (error) {
      setReport(String(error));
    } finally {
      setSecret("");
      setBusy(false);
    }
  }

  async function connect() {
    setBusy(true);
    setReport("Finish signing in through your browser, then return here.");
    try {
      setReport(await invoke<string>("connect_google", { gmail, events, cloudMail: gmail && cloud }));
    } catch (error) {
      setReport(String(error));
    } finally {
      setCloud(false);
      setBusy(false);
      refresh();
    }
  }

  return (
    <section className="card">
      <h2>Connect Google</h2>
      {saved === null && report && <button type="button" className="secondary"
        onClick={() => void checkSecret()}>Retry secret check</button>}
      {saved && !editing ? (
        <div className="row">
          <span>Google client secret saved on this PC.</span>
          <button type="button" className="link" disabled={busy}
            onClick={() => setEditing(true)}>Manage secret</button>
        </div>
      ) : saved !== null && (
        <>
          <label>
            Google client secret
            <input type="password" autoComplete="off" spellCheck={false} disabled={busy}
              value={secret} placeholder={saved ? "Paste a replacement secret" : "Paste the Desktop app client secret"}
              onChange={e => setSecret(e.target.value)} />
          </label>
          <p className="muted">Use the secret for the built-in Desktop client. Windows Credential Manager
            stores it for Gmail and Calendar. Do not enter your Google password.</p>
          {saved && <p className="muted">Removing the secret keeps existing tokens, but Gmail and Calendar
            may stop syncing when those tokens expire.</p>}
          <div className="row">
            <button type="button" disabled={busy || !secret.trim()} onClick={() => void updateSecret(false)}>
              {saved ? "Replace secret" : "Save secret"}
            </button>
            {saved && <>
              <button type="button" className="secondary" disabled={busy}
                onClick={() => { setEditing(false); setSecret(""); }}>Cancel</button>
              <button type="button" className="secondary" disabled={busy}
                onClick={() => void updateSecret(true)}>Remove secret</button>
            </>}
          </div>
        </>
      )}
      <p>Choose what to use with your Google account. Sign-in stays in your browser.</p>
      <label><input type="checkbox" disabled={busy || hasMail} checked={gmail || hasMail}
        onChange={e => setMail(e.target.checked)} />
        Gmail · {hasMail ? "Already set up" : "Read inbox messages for rules and verification codes"}
      </label>
      <label><input type="checkbox" disabled={busy || hasCalendar} checked={events || hasCalendar}
        onChange={e => setCalendar(e.target.checked)} />
        Calendar · {hasCalendar ? "Already set up" : "See upcoming events and add events to your primary calendar"}
      </label>
      {gmail && <label><input type="checkbox" disabled={busy} checked={cloud}
        onChange={e => setCloud(e.target.checked)} />
        Allow AI filtering and chat to share mail content with configured providers (optional)
      </label>}
      {events && <p className="muted">Asking the assistant about events can share event details with your chat provider.</p>}
      {(!hasMail || !hasCalendar) && <button disabled={busy || !saved || editing || (!gmail && !events)}
        onClick={() => void connect()}>Continue with Google</button>}
      <p role="status">{report}</p>
      <p className="muted">Disconnect below to switch accounts or change mail sharing. Disconnecting keeps cached data on this PC.</p>
    </section>
  );
}
