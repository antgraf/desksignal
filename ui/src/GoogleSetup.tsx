import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

export type ConnectionStatus = "checking" | "unavailable" | "disconnected" | "connected";
export type GmailStatus = ConnectionStatus | "waiting" | "saved";
type Props = {
  gmailStatus: GmailStatus;
  calendarStatus: ConnectionStatus;
  refresh: (gmail: boolean, calendar: boolean) => void;
  onAdvanced: () => void;
};

export function GoogleSetup({ gmailStatus, calendarStatus, refresh, onAdvanced }: Props) {
  const [mail, setMail] = useState(true);
  const [calendar, setCalendar] = useState(true);
  const [cloud, setCloud] = useState(false);
  const [busy, setBusy] = useState(false);
  const [report, setReport] = useState("");
  const [secretError, setSecretError] = useState("");
  const [saved, setSaved] = useState<boolean | null>(null);
  const [editing, setEditing] = useState(false);
  const [secret, setSecret] = useState("");
  const checking = gmailStatus === "checking" || calendarStatus === "checking";
  const canAddMail = gmailStatus === "disconnected";
  const canAddCalendar = calendarStatus === "disconnected";
  const showChoices = canAddMail && canAddCalendar;
  // When only one service remains, a previous checkbox choice must not block it.
  const gmail = canAddMail && (!showChoices || mail);
  const events = canAddCalendar && (!showChoices || calendar);
  const previous = useRef({ gmailStatus, calendarStatus });

  useEffect(() => {
    // Don't leave an authorization report on screen after a disconnect.
    if ((canAddMail && ["connected", "saved"].includes(previous.current.gmailStatus)) ||
        (canAddCalendar && previous.current.calendarStatus === "connected")) {
      setReport("");
    }
    // A status refresh may pass through checking or unavailable between
    // authorization and disconnect. Keep the last settled service state.
    if (gmailStatus !== "checking" && gmailStatus !== "unavailable") previous.current.gmailStatus = gmailStatus;
    if (calendarStatus !== "checking" && calendarStatus !== "unavailable") previous.current.calendarStatus = calendarStatus;
  }, [gmailStatus, calendarStatus]);

  async function checkSecret() {
    setSecretError("");
    try {
      setSaved(await invoke<boolean>("google_has_client_secret"));
    } catch (error) {
      setSecretError(String(error));
    }
  }

  useEffect(() => { void checkSecret(); }, []);

  async function updateSecret(remove: boolean) {
    setBusy(true);
    setSecretError("");
    setReport("");
    try {
      if (remove) await invoke("google_clear_client_secret");
      else await invoke("google_save_client_secret", { secret: secret.trim() });
      setSaved(!remove);
      setEditing(false);
    } catch (error) {
      setSecretError(String(error));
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
      refresh(gmail, events);
    }
  }

  return (
    <section className="card">
      <h2>Connect Google</h2>
      {secretError && <p role="alert" className="error">{secretError}</p>}
      {saved === null && secretError && <button type="button" className="secondary"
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
                onClick={() => { setEditing(false); setSecret(""); setSecretError(""); }}>Cancel</button>
              <button type="button" className="secondary" disabled={busy}
                onClick={() => void updateSecret(true)}>Remove secret</button>
            </>}
          </div>
        </>
      )}
      {checking ? <p>Checking Google connections…</p> : <>
        {gmailStatus === "connected" && <p><strong>Gmail</strong> · Connected</p>}
        {gmailStatus === "waiting" && <p>Gmail · Waiting for Google sign-in</p>}
        {gmailStatus === "saved" && <p>Gmail · Sign-in saved. Check sync status in <a href="#gmail">Gmail</a>.</p>}
        {gmailStatus === "unavailable" && <p>Gmail · Checking status again…</p>}
        {calendarStatus === "connected" && <p><strong>Calendar</strong> · Connected</p>}
        {calendarStatus === "unavailable" && <div className="row">
          <p>Could not check Calendar.</p>
          <button type="button" className="link" disabled={busy}
            onClick={() => refresh(false, true)}>Retry Calendar status</button>
        </div>}
        {showChoices ? <>
          <p>Select one or both services. Sign-in opens in your browser.</p>
          <label className="check"><input type="checkbox" disabled={busy} checked={mail}
            onChange={e => { setMail(e.target.checked); setCloud(false); }} />
            Gmail · Read inbox messages for rules and verification codes
          </label>
          <label className="check"><input type="checkbox" disabled={busy} checked={calendar}
            onChange={e => setCalendar(e.target.checked)} />
            Calendar · See upcoming events and add events to your primary calendar
          </label>
        </> : gmail ? (
          <p>Allow read-only access to Gmail for rules and verification codes. Mail stays local by default.</p>
        ) : events ? (
          <p>Allow Calendar access to see upcoming events and add events to your primary calendar.</p>
        ) : null}
        {gmail && <label className="check"><input type="checkbox" disabled={busy} checked={cloud}
          onChange={e => setCloud(e.target.checked)} />
          Allow AI filtering and chat to share mail content with configured providers (optional)
        </label>}
        {events && <p className="muted">Asking the assistant about events can share event details with your chat provider.</p>}
        {(canAddMail || canAddCalendar) && <button disabled={busy || !saved || editing || (!gmail && !events)}
          onClick={() => void connect()}>
          {showChoices ? "Continue with Google" : gmail ? "Connect Gmail" : "Connect Calendar"}
        </button>}
      </>}
      {report && <p role="status">{report}</p>}
      {(gmailStatus === "connected" || calendarStatus === "connected") &&
        <p className="muted">To switch accounts, disconnect the service below. Cached data stays on this PC.</p>}
      <div className="row">
        <button type="button" className="link" disabled={busy} onClick={onAdvanced}>Advanced Google setup</button>
      </div>
    </section>
  );
}
