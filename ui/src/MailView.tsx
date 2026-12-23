import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type MailMessage = {
  uid: number;
  sender: string;
  subject: string;
  snippet: string;
  otp: string | null;
  action: string;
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
  waitingForGoogle: boolean;
  email: string | null;
  detail: string | null;
  messages: MailMessage[];
  rules: MailRule[];
};

export function MailView() {
  const [mail, setMail] = useState<MailSnapshot | null>(null);
  const [email, setEmail] = useState("");
  const [clientId, setClientId] = useState("");
  const [clientSecret, setClientSecret] = useState("");
  const [appPassword, setAppPassword] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function load() {
    try {
      const next = await invoke<MailSnapshot>("mail_snapshot");
      setMail(next);
      if (next.email) setEmail((current) => current || next.email || "");
    } catch (err) {
      setError(String(err));
    }
  }

  useEffect(() => {
    void load();
    const timer = window.setInterval(() => void load(), 1500);
    return () => window.clearInterval(timer);
  }, []);

  async function run(action: () => Promise<void>) {
    setBusy(true);
    try {
      await action();
      setError(null);
      await load();
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  async function connectOauth() {
    await run(async () => {
      await invoke("mail_save_client", { email, clientId, clientSecret });
      await invoke("mail_begin_oauth");
    });
  }

  async function connectPassword() {
    await run(async () => {
      await invoke("mail_connect_app_password", { email, password: appPassword });
    });
  }

  async function refresh() {
    await run(async () => {
      const next = await invoke<MailSnapshot>("mail_refresh");
      setMail(next);
    });
  }

  async function disconnect() {
    await run(async () => {
      await invoke("mail_disconnect");
    });
  }

  async function addRule(sender: string, action: string) {
    await run(async () => {
      await invoke("mail_one_click_rule", { sender, action });
    });
  }

  async function removeRule(id: number) {
    await run(async () => {
      await invoke("mail_delete_rule", { id });
    });
  }

  async function copyOtp(code: string) {
    await navigator.clipboard.writeText(code);
    setCopied(code);
    window.setTimeout(() => setCopied(null), 1500);
  }

  return (
    <>
      <section className="card">
        <h2>Gmail</h2>
        <p className="muted">
          Bring your own Google desktop OAuth client. Tokens stay in the OS secret store. DeskSignal reads
          Gmail over IMAP and does not log message bodies.
        </p>
        <p>
          {mail?.connected
            ? `Connected as ${mail.email ?? "Gmail"}`
            : mail?.waitingForGoogle
              ? "Waiting for Google sign-in"
              : "Not connected"}
        </p>
        {mail?.detail ? <p className="muted">{mail.detail}</p> : null}
        {!mail?.connected ? (
          <>
            <label>
              Gmail address
              <input type="text" value={email} onChange={(event) => setEmail(event.target.value)} />
            </label>
            <label>
              OAuth client ID
              <input type="text" value={clientId} onChange={(event) => setClientId(event.target.value)} />
            </label>
            <label>
              OAuth client secret
              <input
                type="text"
                value={clientSecret}
                onChange={(event) => setClientSecret(event.target.value)}
              />
            </label>
            <div className="row">
              <button type="button" disabled={busy} onClick={() => void connectOauth()}>
                Connect with Google
              </button>
            </div>
            <label>
              App password fallback
              <input
                type="text"
                value={appPassword}
                onChange={(event) => setAppPassword(event.target.value)}
              />
            </label>
            <div className="row">
              <button type="button" className="secondary" disabled={busy} onClick={() => void connectPassword()}>
                Connect with app password
              </button>
            </div>
          </>
        ) : (
          <div className="row">
            <button type="button" disabled={busy} onClick={() => void refresh()}>
              Refresh mail
            </button>
            <button type="button" className="secondary" disabled={busy} onClick={() => void disconnect()}>
              Disconnect Gmail
            </button>
          </div>
        )}
      </section>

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
        {copied ? <p className="muted">Copied {copied}.</p> : null}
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

      {error ? <p className="error">{error}</p> : null}
    </>
  );
}
