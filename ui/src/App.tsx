import { listen } from "@tauri-apps/api/event";
import { Preview } from "./Preview";
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { GoogleSetup, type ConnectionStatus, type GmailStatus } from "./GoogleSetup";
import { CalendarView } from "./CalendarView";
import { FilterView } from "./FilterView";
import { MailView } from "./MailView";

import { Preferences, usePreferences, type Schema, type Settings } from "./Preferences";
import { useThemePreview } from "./theme";

type Plugin = {
  id: string; name: string; release: string; state: string; phase: string;
  features: string[]; controlHandle?: string; connectionHandle?: string;
  issue?: string; chat: boolean; filtering: boolean;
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
  selection: string;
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
  plugins: Plugin[];
  pluginsRevision: number;
  configRevision: number;
  chatDestination?: string;
  launchAtLogin: boolean;
  dataDir: string;
  messagesRiskAcknowledged: boolean;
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
  const [pilot, setPilot] = useState<boolean | null>(null);
  const [googleError, setGoogleError] = useState(false);
  const [advanced, setAdvanced] = useState(false);
  const [gmailStatus, setGmailStatus] = useState<GmailStatus>("checking");
  const [calendarStatus, setCalendarStatus] = useState<ConnectionStatus>("checking");
  const [mailRevision, setMailRevision] = useState(0);
  const [calendarRevision, setCalendarRevision] = useState(0);
  const manualSetup = pilot === false || advanced;

  function checkGoogle() {
    setGoogleError(false);
    void invoke<boolean>("google_configured").then(setPilot).catch(() => setGoogleError(true));
  }
  useEffect(checkGoogle, []);

  function refreshGoogle(gmail: boolean, calendar: boolean) {
    if (gmail) {
      setGmailStatus("checking");
      setMailRevision(n => n + 1);
    }
    if (calendar) {
      setCalendarStatus("checking");
      setCalendarRevision(n => n + 1);
    }
  }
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

  const [events, setEvents] = useState<StoredEvent[]>([]);
  const [chosen, choose] = useState("");
  const providers = snapshot?.plugins.filter(p => p.phase !== "invalid") ?? [];
  const provider = providers.find(p => p.id === chosen) ?? (providers.length === 1 ? providers[0] : undefined);
  const handle = provider?.connectionHandle;
  const ready = !!handle;
  const has = (name: string) => !!provider?.features.includes(name);
  const active = useRef<string | undefined>(undefined);
  const latest = useRef(-1);
  const serial = useRef(0);
  const selected = useRef("");
  const inPreview = useRef(preview);
  inPreview.current = preview;
  const { recipient, messages = [], reply = "", sendNote } = thread ?? {};

  function clearSession() {
    // Ignore reads that complete after the helper loses the session.
    session.current++;
    setEvents([]);
    setSmsRules([]);
    setCopiedSms(false);
    setConversations([]);
    setThread(null);
  }

  async function load() {
    try {
      const task = ++serial.current;
      const next = await invoke<Snapshot>("get_snapshot");
      if (task !== serial.current || next.pluginsRevision < latest.current) return;
      latest.current = next.pluginsRevision;
      const valid = next.plugins.filter(p => p.phase !== "invalid");
      const p = valid.find(p => p.id === selected.current) ?? (valid.length === 1 ? valid[0] : undefined);
      if (active.current !== p?.connectionHandle) {
        clearSession();
        active.current = p?.connectionHandle;
      }
      setSnapshot(next);
      preferences.setBase(current => current ?? next.settings);
      if (!inPreview.current && p?.connectionHandle && p.features.includes("inbox.receive")) {
        const data = await invoke<{events: StoredEvent[]; rules: typeof smsRules}>("plugin_data", {handle: p.connectionHandle});
        if (task === serial.current && active.current === p.connectionHandle) {
          setEvents(data.events);
          setSmsRules(data.rules);
        }
      }
    } catch (err) {
      setError(String(err));
    }
  }

  useEffect(() => {
    void load();
    const reload = () => void load();
    const stop = listen<number>("plugins-changed", e => {
      if (e.payload >= latest.current) reload();
    });
    window.addEventListener("focus", reload);
    return () => {
      window.removeEventListener("focus", reload);
      void stop.then(f => f());
    };
  }, []);

  useEffect(() => {
    if (!snapshot?.plugins.length) return;
    void load();
    const timer = window.setInterval(() => void load(), 1500);
    return () => window.clearInterval(timer);
  }, [preview, chosen, snapshot?.plugins.length]);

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

  function control(action: string) {
    return run(async () => {
      if (action === "sign_out") clearSession();
      await invoke("plugin_control", { id: provider?.id, control: provider?.controlHandle, action });
      await load();
    });
  }

  function share(chat: boolean, filtering: boolean) {
    return run(async () => {
      await invoke("plugin_sharing", {handle, chat, filtering, revision: snapshot?.configRevision});
      await load();
    });
  }

  async function loadConversations() {
    await run(async () => {
      const current = session.current;
      const next = await invoke<Conversation[]>("list_conversations", {handle});
      if (current !== session.current) return;
      if (recipient && !next.some(item =>
        item.name === recipient.name && item.conversationId === recipient.conversationId
      )) setThread(null);
      setConversations(next);
    });
  }

  async function openConversation(recipient: Conversation) {
    const current = session.current;
    const { conversationId } = recipient;
    setThread(null);
    await run(async () => {
      const { messages, selection } = await invoke<{ messages: SmsMessage[]; selection: string }>("list_messages", { handle, conversationId });
      if (current === session.current) {
        setUnconfirmed(false);
        setThread({ recipient, selection, messages, reply: "", sendNote: null });
      }
    });
  }

  async function send() {
    if (!thread || !reply.trim() || !ready || busy) return;
    const current = session.current;
    const { conversationId } = thread.recipient;
    await run(async () => {
      const result = await invoke<SendResult>("send_reply", { handle, selection: thread.selection, conversationId, text: reply });
      // Even if the helper stopped mid-send, keep a content-free warning visible.
      setUnconfirmed(result.status === "unknown");
      if (current !== session.current) return;
      if (result.status === "unknown") {
        setThread({ ...thread, sendNote: null });
      } else {
        const sent = { ...thread, reply: "", sendNote: `Send status: ${result.status}.` };
        setThread(sent);
        const { messages, selection } = await invoke<{ messages: SmsMessage[]; selection: string }>("list_messages", { handle, conversationId });
        if (current === session.current) setThread({ ...sent, selection, messages });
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

  const phase = provider?.state || provider?.phase || "";
  const texts = providers.some(p => p.features.includes("threads.read") || p.features.includes("inbox.receive"));

  return (
    <main>
      <header>
        <h1>DeskSignal</h1>
        <button onClick={() => setPreview(true)}>Preview workspace</button>
        {preview && snapshot && <Preview key={String(texts)} texts={texts} exit={settings => {
          setPreview(false);
          if (settings) requestAnimationFrame(() => document.getElementById("settings-heading")?.focus());
        }} />}
      </header>
      {googleError && <section className="card">
        <p role="alert">Could not check Google setup.</p>
        <button type="button" onClick={checkGoogle}>Retry Google setup</button>
      </section>}
      {pilot && (advanced ? (
        <section className="card">
          <h2>Advanced Google setup</h2>
          <p>Use your own credentials in <a href="#gmail">Gmail</a> or <a href="#calendar">Google Calendar</a> below.</p>
          <button type="button" onClick={() => setAdvanced(false)}>Back to Connect Google</button>
        </section>
      ) : (
        <GoogleSetup gmailStatus={gmailStatus} calendarStatus={calendarStatus}
          refresh={refreshGoogle} onAdvanced={() => setAdvanced(true)} />
      ))}

      {snapshot && providers.some(p => p.id === "google.messages") && !snapshot.messagesRiskAcknowledged ? (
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

      {!!snapshot?.plugins.length && <section className="card">
        <h2>Connections</h2>
        {snapshot.plugins.filter(p => p.phase === "invalid").map((p,i) =>
          <p key={i} role="alert">{p.name} · {p.issue}</p>)}
        {providers.length > 1 && <label>Provider
          <select value={chosen} onChange={e => {
            selected.current = e.target.value;
            clearSession();
            choose(e.target.value);
          }}>
            <option value="">Choose a connection</option>
            {providers.map(p => <option key={p.id} value={p.id}>{p.name} · {p.id}</option>)}
          </select>
        </label>}
        {provider && <>
          <h3>{provider.name} · {provider.release}</h3>
          {provider.id === "google.messages" && <p className="muted">
            Using Google Messages here is unofficial web automation. It carries Terms of Service and account
            risk. Sends stay under your control. Choose Send reply or confirm a draft to send a text.
          </p>}
          <div className="state">{STATE_TEXT[phase] ?? phase}</div>
          {provider.issue && <p role="alert">{provider.issue}</p>}
          <div className="row">
            {has("connection.ui") && <>
              <button disabled={busy} onClick={() => void control("show")}>Open {provider.name}</button>
              <button disabled={busy} onClick={() => void control("hide")}>Hide window</button>
              {ready && <button disabled={busy} onClick={() => void control("sign_out")}>Sign out</button>}
            </>}
            {provider.phase === "failed" && provider.controlHandle &&
              <button disabled={busy} onClick={() => void control("retry")}>Retry</button>}
            <button disabled={busy} onClick={() => void load()}>Refresh status</button>
          </div>
          {has("inbox.receive") && <>
            <p>History and rules stay on this device and are hidden after reconnecting. Sharing ends when the connection or settings change.</p>
            {snapshot.chatDestination && <label><input type="checkbox" checked={provider.chat} disabled={busy}
              onChange={e => void share(e.target.checked, provider.filtering)} />
              Share recent texts with chat · {snapshot.chatDestination}</label>}
            {snapshot.settings.classifierBackend === "cloud" && <label><input type="checkbox" checked={provider.filtering} disabled={busy}
              onChange={e => void share(provider.chat, e.target.checked)} />
              Filter new texts with TypeSafe Jev · jev-latest · https://api.typesafe.ai/v1/systemone</label>}
          </>}
        </>}
      </section>}

      {has("threads.read") && <>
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
        {has("threads.reply") && <><label>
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
        </>}
        {sendNote && <p className="muted">{sendNote}</p>}
      </section>
      </>}
      {unconfirmed && <p className="error" role="alert">Not confirmed. It may have been sent. Check the conversation before sending again.</p>}

      {has("inbox.receive") && <>
      <section className="card">
        <h2>Incoming</h2>
        {events.length ? (
          <ul className="list">
            {events.map((event) => (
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
                        await invoke("sms_one_click_rule", { handle, sender: event.sender, action: "silence" });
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
                        await invoke("sms_one_click_rule", { handle, sender: event.sender, action: "notify" });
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
                      await invoke("sms_delete_rule", { handle, id: rule.id });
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

      </>}
      <FilterView />
      <MailView manualSetup={manualSetup} revision={mailRevision} onStatus={setGmailStatus} />
      <CalendarView manualSetup={manualSetup} revision={calendarRevision} onStatus={setCalendarStatus} />
      <section className="card">
        <h2>Quick assistant</h2>
        <p className="muted">Open a separate chat window. Use tools for connected accounts.</p>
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
        <button type="button" disabled={busy} onClick={() => {
          if (window.confirm("Delete all local plugin history and rules, including older installations, and clear the classifier cache? This keeps accounts paired.")) {
            void run(async () => { await invoke("delete_plugin_data", {confirmed:true}); clearSession(); await load(); });
          }
        }}>Delete local plugin data</button>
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
              included chat and TypeSafe API keys in plain text. Account credentials stay on this device.</p>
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
