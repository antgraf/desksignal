import { Preview } from "./Preview";
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { GoogleSetup } from "./GoogleSetup";
import { CalendarView } from "./CalendarView";
import { FilterView } from "./FilterView";
import { MailView } from "./MailView";

import { Preferences, usePreferences, type Schema, type Settings } from "./Preferences";
import { useThemePreview } from "./theme";

type HelperSnapshot = {
  running: boolean;
  state: string;
  version: string | null;
  detail: string | null;
  helperPath: string | null;
  trayLabel: string;
};

type StoredEvent = {
  id: number;
  conversationId: string;
  sender: string;
  body: string;
  source: string;
  receivedAt: string;
  otp: string | null;
  action: string;
  filterSource: string;
};

type Conversation = {
  accountPath: string;
  conversationId: string;
  name: string;
  snippet: string;
  unread: boolean;
  muted: boolean;
  time: string;
};

type SmsMessage = {
  messageId: string;
  outgoing: boolean;
  text: string;
  kind: string | null;
  status: string | null;
  time: string;
};

type Thread = {
  recipient: Conversation;
  messages: SmsMessage[];
  reply: string;
  sendNote: string | null;
};

type SendResult = {
  status: string;
  messageId: string | null;
  kind: string | null;
  conversationId: string | null;
};

type Snapshot = {
  schema: Schema;
  settingsWarnings: string[];
  settings: Settings;
  helper: HelperSnapshot;
  launchAtLogin: boolean;
  dataDir: string;
  messagesRiskAcknowledged: boolean;
  events: StoredEvent[];
  smsStorageWarning: string | null;
};

const STATE_TEXT: Record<string, string> = {
  starting: "Starting",
  loading: "Loading",
  signed_out: "Signed out",
  pairing: "Pairing",
  ready: "Ready",
  phone_offline: "Phone offline",
  paused: "Paused",
  in_use_elsewhere: "In use elsewhere",
  network_error: "Network error",
  layout_changed: "Page changed",
  helper_missing: "Helper missing",
  stopped: "Stopped",
  fatal: "Helper failed",
};

export function App() {
  const [pilot, setPilot] = useState(false);
  const [hasMail, setHasMail] = useState(false);
  const [hasCalendar, setHasCalendar] = useState(false);
  const [revision, setRevision] = useState(0);
  useEffect(() => { void invoke<boolean>("google_configured").then(setPilot).catch(() => setPilot(false)); }, []);
  const [preview, setPreview] = useState(true);
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const preferences = usePreferences();
  const draft = preferences.values;
  useThemePreview(draft ? draft.theme ?? "system" : undefined);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const dialog = useRef<HTMLDialogElement>(null);
  const [operation, setOperation] = useState<"Export" | "Import" | "Reset">("Export");
  const [warnings, setWarnings] = useState<string[]>([]);

  function confirmSettings(action: typeof operation) {
    setOperation(action);
    dialog.current?.showModal();
  }

  async function transfer(includeSecrets = false) {
    dialog.current?.close();
    await run(async () => {
      if (operation === "Export") {
        await invoke("export_settings", { includeSecrets });
        return;
      }
      const report = await invoke<{ settings: Settings; warnings: string[] } | null>(
        operation === "Import" ? "import_settings" : "reset_settings",
      );
      if (!report) return;
      preferences.replace(report.settings);
      setWarnings(report.warnings);
      await load();
    });
  }
  const [conversations, setConversations] = useState<Conversation[]>([]);
  const [thread, setThread] = useState<Thread | null>(null);
  const [unconfirmed, setUnconfirmed] = useState(false);
  const session = useRef(0);
  const [busy, setBusy] = useState(false);
  const [notifyNote, setNotifyNote] = useState<string | null>(null);
  const [smsRules, setSmsRules] = useState<{ id: number; sender: string; action: string }[]>([]);
  const [copiedSms, setCopiedSms] = useState(false);

  const ready = snapshot?.helper.state === "ready";
  const { recipient, messages = [], reply = "", sendNote } = thread ?? {};

  function clearSession() {
    // Ignore reads that complete after the helper loses the session.
    session.current++;
    setConversations([]);
    setThread(null);
  }

  async function load() {
    try {
      const next = await invoke<Snapshot>("get_snapshot");
      if (next.helper.state !== "ready") clearSession();
      setSnapshot(next);
      preferences.setBase(current => current ?? next.settings);
      try {
        setSmsRules(await invoke("sms_list_rules"));
      } catch {
        /* SMS rules load with the snapshot. */
      }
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
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  async function refresh() {
    await run(async () => {
      const helper = await invoke<HelperSnapshot>("refresh_status");
      if (helper.state !== "ready") clearSession();
      setSnapshot((current) => (current ? { ...current, helper } : current));
    });
  }

  async function openMessages() {
    await run(async () => {
      await invoke("show_messages");
    });
  }

  async function hideMessages() {
    await run(async () => {
      await invoke("hide_messages");
    });
  }

  async function signOut() {
    await run(async () => {
      clearSession();
      setUnconfirmed(false);
      await invoke("sign_out_messages");
      await load();
    });
  }

  async function loadConversations() {
    await run(async () => {
      const current = session.current;
      const next = await invoke<Conversation[]>("list_conversations");
      if (current !== session.current) return;
      if (recipient && !next.some(item =>
        item.accountPath === recipient.accountPath && item.conversationId === recipient.conversationId
      )) setThread(null);
      setConversations(next);
    });
  }

  async function openConversation(recipient: Conversation) {
    const current = session.current;
    const { accountPath, conversationId } = recipient;
    setThread(null);
    await run(async () => {
      const messages = await invoke<SmsMessage[]>("list_messages", { accountPath, conversationId });
      if (current === session.current) {
        setUnconfirmed(false);
        setThread({ recipient, messages, reply: "", sendNote: null });
      }
    });
  }

  async function send() {
    if (!thread || !reply.trim() || !ready || busy) return;
    const current = session.current;
    const { accountPath, conversationId } = thread.recipient;
    await run(async () => {
      const result = await invoke<SendResult>("send_reply", { accountPath, conversationId, text: reply });
      // Even if the helper stopped mid-send, keep a content-free warning visible.
      setUnconfirmed(result.status === "unknown");
      if (current !== session.current) return;
      if (result.status === "unknown") {
        setThread({ ...thread, sendNote: null });
      } else {
        const sent = { ...thread, reply: "", sendNote: `Send status: ${result.status}.` };
        setThread(sent);
        const messages = await invoke<SmsMessage[]>("list_messages", { accountPath, conversationId });
        if (current === session.current) setThread({ ...sent, messages });
      }
    });
  }

  async function save() {
    if (!draft) return;
    await run(async () => {
      await preferences.save();
      setSaved(true);
      window.setTimeout(() => setSaved(false), 1500);
      await load();
    });
  }

  async function notify() {
    await run(async () => {
      await invoke("test_notification");
      setNotifyNote("Sent a test notification. Check the Windows notification area.");
    });
  }

  async function acknowledgeRisk() {
    await run(async () => {
      await invoke("acknowledge_messages_risk");
      setSnapshot(current => current && { ...current, messagesRiskAcknowledged: true });
    });
  }

  const helper = snapshot?.helper;
  const stateLabel = helper ? (STATE_TEXT[helper.state] ?? helper.state) : "Starting";

  return (
    <main>
      <header>
        <h1>DeskSignal</h1>
        <button onClick={() => setPreview(true)}>Preview workspace</button>
        {preview && <Preview exit={settings => {
          setPreview(false);
          if (settings) requestAnimationFrame(() => document.getElementById("settings-heading")?.focus());
        }} />}
        <p className="muted">
          Sign in to Google Messages, read a conversation, and send a reply. This uses the official web client.
          Google offers no API for that.
        </p>
      </header>
      {pilot && <GoogleSetup hasMail={hasMail} hasCalendar={hasCalendar}
        refresh={() => setRevision(n => n + 1)} />}

      {snapshot && !snapshot.messagesRiskAcknowledged ? (
        <section className="card warning" aria-labelledby="messages-risk-title">
          <h2 id="messages-risk-title">Google Messages account risk</h2>
          <p>
            DeskSignal drives the official Google Messages website from this PC. Google offers no API for
            that. Automating the web client can conflict with Google&apos;s Terms of Service and can put the
            Google account at risk, including a lock or restriction. This is for personal use.
          </p>
          <p>
            DeskSignal sends a text only when you choose <strong>Send reply</strong> or confirm a draft in
            the assistant. It does not send messages on its own.
          </p>
          <div className="row">
            <button type="button" disabled={busy} onClick={() => void acknowledgeRisk()}>
              I understand the account risk
            </button>
          </div>
        </section>
      ) : null}

      <section className="card">
        <h2>Messages helper</h2>
        <p className="muted">
          Using Google Messages here is unofficial web automation. It carries Terms of Service and account
          risk. Sends stay under your control. Choose Send reply or confirm a draft to send a text.
        </p>
        <div className="state">{stateLabel}</div>
        <p className="muted">{helper?.trayLabel ?? "DeskSignal"}</p>
        <p>Version: {helper?.version ?? "unknown"}</p>
        <p className="muted">Helper: {helper?.helperPath ?? "not found"}</p>
        {helper?.detail ? <p className="muted">{helper.detail}</p> : null}
        <div className="row">
          <button type="button" disabled={busy} onClick={() => void openMessages()}>
            Open Google Messages
          </button>
          <button type="button" className="secondary" disabled={busy} onClick={() => void hideMessages()}>
            Hide window
          </button>
          <button type="button" className="secondary" disabled={busy} onClick={() => void signOut()}>
            Sign out
          </button>
          <button type="button" className="secondary" disabled={busy} onClick={() => void refresh()}>
            Refresh status
          </button>
        </div>
      </section>

      <section className="card">
        <h2>Conversations</h2>
        <p className="muted">Opening a conversation can mark it as read on the phone.</p>
        <div className="row">
          <button type="button" disabled={busy || !ready} onClick={() => void loadConversations()}>
            List conversations
          </button>
        </div>
        <ul className="list">
          {conversations.map((conversation) => (
            <li key={conversation.conversationId}>
              <button
                type="button"
                className={recipient?.conversationId === conversation.conversationId ? "choice selected" : "choice"}
                disabled={busy || !ready}
                onClick={() => void openConversation(conversation)}
              >
                <strong>{conversation.name}</strong>
                <span>{conversation.snippet}</span>
              </button>
            </li>
          ))}
        </ul>
      </section>

      <section className="card">
        <h2>{recipient ? `Conversation with ${recipient.name || recipient.conversationId}` : "Conversation"}</h2>
        {!thread ? <p className="muted">Choose a conversation to read it.</p> : null}
        <ul className="list">
          {messages.map((message) => (
            <li key={message.messageId} className={message.outgoing ? "outgoing" : "incoming"}>
              <span className="muted">{message.outgoing ? "You" : "Them"} · {message.time}</span>
              <div>{message.text}</div>
            </li>
          ))}
        </ul>
        <label>
          Reply
          <input
            type="text"
            value={reply}
            disabled={!thread || busy || !ready}
            onChange={(event) => thread && setThread({ ...thread, reply: event.target.value })}
          />
        </label>
        <div className="row">
          <button type="button" disabled={!thread || !reply.trim() || busy || !ready} onClick={() => void send()}>
            Send reply
          </button>
        </div>
        {unconfirmed && (
          <p className="error" role="alert">Not confirmed. It may have been sent. Check the conversation before sending again.</p>
        )}
        {sendNote && <p className="muted">{sendNote}</p>}
      </section>

      <section className="card">
        <h2>Incoming</h2>
        {snapshot?.smsStorageWarning ? <p role="alert" className="error">{snapshot.smsStorageWarning}</p> : null}
        {snapshot?.events.length ? (
          <ul className="list">
            {snapshot.events.map((event) => (
              <li key={event.id} className="incoming">
                <strong>{event.sender}</strong>
                <div>{event.body}</div>
                <span className="muted">
                  {event.receivedAt} · {event.action}
                  {event.filterSource ? ` · ${event.filterSource}` : ""}
                </span>
                {event.otp ? (
                  <div className="row">
                    <span className="otp">{event.otp}</span>
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => {
                        void navigator.clipboard.writeText(event.otp!).then(() => {
                          setCopiedSms(true);
                          window.setTimeout(() => setCopiedSms(false), 1500);
                        });
                      }}
                    >
                      Copy code
                    </button>
                  </div>
                ) : null}
                <div className="row">
                  <button
                    type="button"
                    className="secondary"
                    disabled={busy}
                    onClick={() =>
                      void run(async () => {
                        await invoke("sms_one_click_rule", { sender: event.sender, action: "silence" });
                        await load();
                      })
                    }
                  >
                    Silence sender
                  </button>
                  <button
                    type="button"
                    className="secondary"
                    disabled={busy}
                    onClick={() =>
                      void run(async () => {
                        await invoke("sms_one_click_rule", { sender: event.sender, action: "notify" });
                        await load();
                      })
                    }
                  >
                    Always notify
                  </button>
                </div>
              </li>
            ))}
          </ul>
        ) : (
          <p className="muted">No incoming messages stored yet.</p>
        )}
        {copiedSms ? <p role="status" className="muted">Code copied.</p> : null}
      </section>

      <section className="card">
        <h2>SMS rules</h2>
        {smsRules.length ? (
          <ul className="list">
            {smsRules.map((rule) => (
              <li key={rule.id} className="row">
                <span>
                  {rule.action} {rule.sender}
                </span>
                <button
                  type="button"
                  className="secondary"
                  disabled={busy}
                  onClick={() =>
                    void run(async () => {
                      await invoke("sms_delete_rule", { id: rule.id });
                      await load();
                    })
                  }
                >
                  Remove
                </button>
              </li>
            ))}
          </ul>
        ) : (
          <p className="muted">One-click Silence or Always notify on an incoming text adds a rule here.</p>
        )}
      </section>

      <FilterView />
      <MailView onStatus={setHasMail} />
      <CalendarView pilot={pilot} revision={revision} onStatus={setHasCalendar} />
      <section className="card">
        <h2>Quick assistant</h2>
        <p className="muted">Open a separate chat window. Tools read mail, SMS, and calendar from this app.</p>
        <div className="row">
          <button
            type="button"
            disabled={busy}
            onClick={() =>
              void run(async () => {
                await invoke("open_assistant");
              })
            }
          >
            Open assistant
          </button>
        </div>
      </section>

      <section className="card">
        <h2 id="settings-heading" tabIndex={-1}>Settings</h2>
        {snapshot?.settingsWarnings?.map(message => <p className="error" role="alert" key={message}>{message}</p>)}
        {snapshot && draft && <Preferences schema={snapshot.schema} values={draft} disabled={busy}
          onChange={(id, value) => preferences.edit({ [id]: value })} />}
        <p className="muted">Saved in {snapshot?.dataDir || "the DeskSignal data folder"}\settings.json.</p>
        <div className="row">
          <button type="button" disabled={busy} onClick={() => void save()}>
            Save settings
          </button>
          <button type="button" className="secondary" disabled={busy || !preferences.dirty} onClick={preferences.discard}>
            Discard
          </button>
          <button type="button" className="secondary" disabled={busy || !draft} onClick={() => confirmSettings("Export")}>
            Export settings
          </button>
          <button type="button" className="secondary" disabled={busy} onClick={() => void notify()}>
            Test notification
          </button>
        </div>
        {saved ? <p className="muted">Saved.</p> : null}
        {notifyNote ? <p className="muted">{notifyNote}</p> : null}
      </section>

      <section className="card danger">
        <h2>Danger area</h2>
        <p>These actions replace saved preferences and discard unsaved settings.</p>
        <div className="row">
          <button disabled={busy || !draft} onClick={() => confirmSettings("Import")}>Import settings</button>
          <button disabled={busy || !draft} onClick={() => confirmSettings("Reset")}>Reset settings</button>
        </div>
        {warnings.length > 0 && (
          <div role="alert">
            <strong>Import warnings</strong>
            <ul>{warnings.map(warning => <li key={warning}>{warning}</li>)}</ul>
            <button className="secondary" onClick={() => setWarnings([])}>Dismiss</button>
          </div>
        )}
      </section>

      <dialog ref={dialog} aria-labelledby="transfer-title">
        <div className="card">
          <h2 id="transfer-title">{operation} settings</h2>
          {operation === "Export" ? (
            <p>Export saved preferences with or without secrets? Anyone who can read the file can see
              included chat and AI Gateway API keys in plain text. Account credentials stay on this device.</p>
          ) : operation === "Import" ? (
            <p>Choose only a trusted file. This replaces preferences, including the chat endpoint and
              cloud filtering choice. Included API keys replace saved keys. Missing settings use defaults.
              A different chat URL clears the current assistant conversation.</p>
          ) : (
            <p>Restore default preferences, including cloud filtering, and disable launch at login?
              API keys, connected accounts, rules and history will be kept.</p>
          )}
          <div className="row">
            <button className="secondary" onClick={() => dialog.current?.close()}>Cancel</button>
            {operation === "Export" ? (
              <>
                <button onClick={() => void transfer()}>Export without secrets</button>
                <button className="danger-action" onClick={() => void transfer(true)}>Export with secrets</button>
              </>
            ) : (
              <button className="danger-action" onClick={() => void transfer()}>
                {operation === "Import" ? "Choose file to import" : "Restore defaults"}
              </button>
            )}
          </div>
        </div>
      </dialog>

      {error ? <p className="error">{error}</p> : null}
    </main>
  );
}
