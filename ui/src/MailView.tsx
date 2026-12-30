import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { GmailStatus } from "./GoogleSetup";

type MailMessage = {
  uid: number;
  sender: string;
  subject: string;
  snippet: string;
  otp: string | null;
  action: string;
  classifiedAction: string;
  receivedAt: string;
};

type MailRule = {
  id: number;
  field: string;
  pattern: string;
  action: string;
};

type MailSnapshot = {
  connected: boolean;
  hasSavedCredentials: boolean;
  waitingForGoogle: boolean;
  email: string | null;
  detail: string | null;
  messages: MailMessage[];
  rules: MailRule[];
};

export function MailView({ manualSetup, revision: googleRevision, onStatus }: {
  manualSetup: boolean; revision: number; onStatus: (status: GmailStatus) => void;
}) {
  const [mail, setMail] = useState<MailSnapshot | null>(null);
  const [email, setEmail] = useState("");
  const [clientId, setClientId] = useState("");
  const [clientSecret, setClientSecret] = useState("");
  const [appPassword, setAppPassword] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [operation, setOperation] = useState({ busy: false });
  const { busy } = operation;
  const [snapshotFailed, setSnapshotFailed] = useState(false);
  const revision = useRef(0);

  useEffect(() => {
    if (!manualSetup) {
      clearSecrets();
      setClientId("");
      setEmail("");
    }
  }, [manualSetup]);

  useEffect(() => {
    if (busy) return;
    const current = ++revision.current;
    let timer: number;
    async function load() {
      try {
        const next = await invoke<MailSnapshot>("mail_snapshot");
        if (revision.current !== current) return;
        setSnapshotFailed(false);
        setMail(next);
        onStatus(next.waitingForGoogle ? "waiting" : next.connected ? "connected"
          : next.hasSavedCredentials ? "saved" : "disconnected");
        if (next.email) setEmail((value) => value || next.email || "");
      } catch {
        if (revision.current !== current) return;
        setSnapshotFailed(true);
        setMail(null);
        onStatus("unavailable");
      }
      timer = window.setTimeout(load, 1500);
    }
    void load();
    return () => {
      ++revision.current;
      window.clearTimeout(timer);
    };
  }, [operation, googleRevision, onStatus]);

  async function run(action: () => Promise<void>) {
    // Invalidate a pending read before a command can change the account.
    ++revision.current;
    setOperation({ busy: true });
    setError(null);
    setCopied(false);
    try {
      await action();
    } catch (err) {
      setError(String(err));
    } finally {
      // Restart reads even if React batched the start and end of a fast command.
      setOperation({ busy: false });
    }
  }

  function clearSecrets() {
    setClientSecret("");
    setAppPassword("");
  }

  async function connectOauth() {
    clearSecrets();
    await run(async () => {
      await invoke("mail_save_client", { email, clientId, clientSecret });
      await invoke("mail_begin_oauth");
    });
  }

  async function connectPassword() {
    clearSecrets();
    await run(async () => {
      await invoke("mail_connect_app_password", { email, password: appPassword });
    });
  }

  async function refresh() {
    clearSecrets();
    await run(async () => {
      await invoke("mail_refresh");
    });
  }

  async function disconnect() {
    clearSecrets();
    setMail(null);
    setEmail("");
    setClientId("");
    await run(async () => {
      await invoke("mail_disconnect");
    });
  }

  async function addRule(sender: string, action: string) {
    await run(async () => {
      await invoke("mail_one_click_rule", { account: mail?.email, sender, action });
    });
  }

  async function removeRule(id: number) {
    await run(async () => {
      await invoke("mail_delete_rule", { account: mail?.email, id });
    });
  }

  async function copyOtp(code: string) {
    const current = revision.current;
    try {
      await navigator.clipboard.writeText(code);
      if (current !== revision.current) return;
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      if (current === revision.current) setError("Couldn't copy the code. Select and copy it manually.");
    }
  }

  const canConnect = mail && !mail.connected && !mail.waitingForGoogle && !mail.hasSavedCredentials;
  // In shared mode the only sign-in prompt belongs to Connect Google.
  if (!manualSetup && canConnect && !error && !mail.detail && !mail.email) return null;

  let status = "Not connected";
  if (snapshotFailed) status = "Can't read Gmail status. Retrying…";
  else if (!mail) status = "Checking Gmail status…";
  else if (mail.waitingForGoogle) status = "Waiting for Google sign-in";
  else if (mail.connected && mail.email) status = `Connected as ${mail.email}`;
  else if (busy) status = "Connecting to Gmail…";
  else if (mail.hasSavedCredentials) status = "Gmail sign-in saved. Waiting for a successful sync.";

  return (
    <>
      <section className="card" id="gmail">
        <h2>Gmail</h2>
        <p role="status">{status}</p>
        {error ? <p role="alert" className="error">{error}</p> : null}
        {mail?.detail ? <p className="muted">{mail.detail}</p> : null}
        {manualSetup && canConnect ? (
          <details>
            <summary>Advanced Gmail setup · IMAP</summary>
            <label>
              Gmail address
              <input type="text" disabled={busy} value={email} onChange={(event) => setEmail(event.target.value)} />
            </label>
            <label>
              OAuth client ID
              <input type="text" disabled={busy} value={clientId} onChange={(event) => setClientId(event.target.value)} />
            </label>
            <label>
              OAuth client secret
              <input
                type="password"
                autoComplete="off"
                disabled={busy}
                value={clientSecret}
                onChange={(event) => setClientSecret(event.target.value)}
              />
            </label>
            <div className="row">
              <button
                type="button"
                disabled={busy || !email.trim() || !clientId.trim() || !clientSecret.trim()}
                onClick={() => void connectOauth()}
              >
                Connect with Google
              </button>
            </div>
            <label>
              App password fallback
              <input
                type="password"
                autoComplete="off"
                disabled={busy}
                value={appPassword}
                onChange={(event) => setAppPassword(event.target.value)}
              />
            </label>
            <div className="row">
              <button
                type="button"
                className="secondary"
                disabled={busy || !email.trim() || !appPassword.trim()}
                onClick={() => void connectPassword()}
              >
                Connect with app password
              </button>
            </div>
          </details>
        ) : null}
        {mail && (mail.connected || mail.waitingForGoogle || mail.email || mail.hasSavedCredentials) ? (
          <div className="row">
            {!mail.waitingForGoogle && (mail.connected || mail.hasSavedCredentials) ? (
              <button type="button" disabled={busy} onClick={() => void refresh()}>
                {mail.connected ? "Refresh mail" : "Retry saved sign-in"}
              </button>
            ) : null}
            <span className="muted">Disconnecting clears the current assistant chat and pending actions.</span>
            <button type="button" className="secondary" disabled={busy} onClick={() => void disconnect()}>
              {mail.waitingForGoogle ? "Cancel sign-in" : "Disconnect Gmail"}
            </button>
          </div>
        ) : null}
      </section>

      {mail?.connected && mail.email && !mail.waitingForGoogle ? (
        <>
          <section className="card">
            <h2>Inbox</h2>
            {mail?.messages.length ? (
              <ul className="list">
                {mail.messages.map((message) => (
                  <li key={message.uid} className="incoming">
                    <strong>{message.sender}</strong>
                    <div>{message.subject}</div>
                    <span className="muted">{message.snippet}</span>
                    <div className="muted">{message.action}</div>
                    {message.otp ? (
                      <div className="row">
                        <span className="otp">{message.otp}</span>
                        <button type="button" disabled={busy} onClick={() => void copyOtp(message.otp!)}>
                          Copy code
                        </button>
                      </div>
                    ) : null}
                    <div className="row">
                      <button
                        type="button"
                        className="secondary"
                        disabled={busy}
                        onClick={() => void addRule(message.sender, "silence")}
                      >
                        Silence sender
                      </button>
                      <button
                        type="button"
                        className="secondary"
                        disabled={busy}
                        onClick={() => void addRule(message.sender, "notify")}
                      >
                        Always notify
                      </button>
                      <button
                        type="button"
                        className="secondary"
                        disabled={busy}
                        onClick={() => void addRule(message.sender, "otp")}
                      >
                        Treat as code
                      </button>
                    </div>
                  </li>
                ))}
              </ul>
            ) : (
              <p className="muted">No Gmail messages stored yet.</p>
            )}
            {copied ? <p role="status" className="muted">Code copied.</p> : null}
          </section>

          <section className="card">
            <h2>Mail rules</h2>
            {mail?.rules.length ? (
              <ul className="list">
                {mail.rules.map((rule) => (
                  <li key={rule.id} className="row">
                    <span>
                      {rule.action} {rule.field} {rule.pattern}
                    </span>
                    <button type="button" className="secondary" disabled={busy} onClick={() => void removeRule(rule.id)}>
                      Remove
                    </button>
                  </li>
                ))}
              </ul>
            ) : (
              <p className="muted">One-click Silence, Always notify, or Treat as code adds a rule here.</p>
            )}
          </section>

        </>
      ) : null}
    </>
  );
}
