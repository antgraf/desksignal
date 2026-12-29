import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type Props = { hasMail: boolean; hasCalendar: boolean; refresh: () => void };

export function GoogleSetup({ hasMail, hasCalendar, refresh }: Props) {
  const [mail, setMail] = useState(true);
  const [calendar, setCalendar] = useState(true);
  const [cloud, setCloud] = useState(false);
  const [busy, setBusy] = useState(false);
  const [report, setReport] = useState("");
  const gmail = mail && !hasMail;
  const events = calendar && !hasCalendar;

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
      {(!hasMail || !hasCalendar) && <button disabled={busy || (!gmail && !events)} onClick={() => void connect()}>Continue with Google</button>}
      <p role="status">{report}</p>
      <p className="muted">Disconnect below to switch accounts or change mail sharing. Disconnecting keeps cached data on this PC.</p>
    </section>
  );
}
