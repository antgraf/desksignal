import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AssistantView } from "./AssistantView";
import { CalendarView } from "./CalendarView";
import { FilterView } from "./FilterView";
import { MailView } from "./MailView";

type Settings = {
  launchAtLogin: boolean;
  notificationsEnabled: boolean;
  helperPath: string;
  classifierBackend: string;
  chatProvider: string;
  chatBaseUrl: string;
  chatModel: string;
};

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

type SendResult = {
  status: string;
  messageId: string | null;
  kind: string | null;
  conversationId: string | null;
};

type Snapshot = {
  settings: Settings;
  helper: HelperSnapshot;
  launchAtLogin: boolean;
  dataDir: string;
  events: StoredEvent[];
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
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const [draft, setDraft] = useState<Settings | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const [conversations, setConversations] = useState<Conversation[]>([]);
  const [selected, setSelected] = useState<string | null>(null);
  const [messages, setMessages] = useState<SmsMessage[]>([]);
  const [reply, setReply] = useState("");
  const [sendNote, setSendNote] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [notifyNote, setNotifyNote] = useState<string | null>(null);
  const [smsRules, setSmsRules] = useState<{ id: number; sender: string; action: string }[]>([]);
  const [copiedSms, setCopiedSms] = useState(false);

  const ready = snapshot?.helper.state === "ready";

  async function load() {
    try {
      const next = await invoke<Snapshot>("get_snapshot");
      setSnapshot(next);
      setDraft((current) => current ?? next.settings);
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
      await invoke("sign_out_messages");
      setConversations([]);
      setMessages([]);
      setSelected(null);
      await load();
    });
  }

  async function loadConversations() {
    await run(async () => {
      const next = await invoke<Conversation[]>("list_conversations");
      setConversations(next);
    });
  }

  async function openConversation(conversationId: string) {
    setSelected(conversationId);
    setSendNote(null);
    await run(async () => {
      const next = await invoke<SmsMessage[]>("list_messages", { conversationId });
      setMessages(next);
    });
  }

  async function send() {
    if (!selected || !reply.trim()) return;
    const text = reply;
    await run(async () => {
      const result = await invoke<SendResult>("send_reply", {
        conversationId: selected,
        text,
      });
      if (result.status === "unknown") {
        setSendNote("Not confirmed. It may have been sent. Check the conversation before sending again.");
      } else {
        setSendNote(`Send status: ${result.status}.`);
        setReply("");
        const next = await invoke<SmsMessage[]>("list_messages", { conversationId: selected });
        setMessages(next);
      }
    });
  }

  async function save() {
    if (!draft) return;
    await run(async () => {
      const latest = await invoke<Snapshot>("get_snapshot");
      const settings = await invoke<Settings>("save_app_settings", {
        settings: {
          ...latest.settings,
          launchAtLogin: draft.launchAtLogin,
          notificationsEnabled: draft.notificationsEnabled,
          helperPath: draft.helperPath,
          classifierBackend: draft.classifierBackend,
        },
      });
      setDraft(settings);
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

  const helper = snapshot?.helper;
  const stateLabel = helper ? (STATE_TEXT[helper.state] ?? helper.state) : "Starting";

  return (
    <main>
      <header>
        <h1>DeskSignal</h1>
        <p className="muted">
          Sign in to Google Messages, read a conversation, and send a reply. This uses the official web client.
          Google offers no API for that.
        </p>
      </header>

      <section className="card">
        <h2>Messages helper</h2>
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
                className={selected === conversation.conversationId ? "choice selected" : "choice"}
                disabled={busy}
                onClick={() => void openConversation(conversation.conversationId)}
              >
                <strong>{conversation.name}</strong>
                <span>{conversation.snippet}</span>
              </button>
            </li>
          ))}
        </ul>
      </section>

      <section className="card">
        <h2>Conversation</h2>
        {messages.length === 0 ? <p className="muted">Choose a conversation to read it.</p> : null}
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
            disabled={!selected || busy}
            onChange={(event) => setReply(event.target.value)}
          />
        </label>
        <div className="row">
          <button type="button" disabled={!selected || !reply.trim() || busy || !ready} onClick={() => void send()}>
            Send reply
          </button>
        </div>
        {sendNote ? <p className={sendNote.startsWith("Not confirmed") ? "error" : "muted"}>{sendNote}</p> : null}
      </section>

      <section className="card">
        <h2>Incoming</h2>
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

      <FilterView settings={draft} onSettings={setDraft} />
      <MailView />
      <CalendarView />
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
      <AssistantView />

      <section className="card">
        <h2>Settings</h2>
        <label className="check">
          <input
            type="checkbox"
            checked={draft?.launchAtLogin ?? false}
            onChange={(event) =>
              setDraft((current) => (current ? { ...current, launchAtLogin: event.target.checked } : current))
            }
          />
          Launch at login
        </label>
        <label className="check">
          <input
            type="checkbox"
            checked={draft?.notificationsEnabled ?? true}
            onChange={(event) =>
              setDraft((current) =>
                current ? { ...current, notificationsEnabled: event.target.checked } : current,
              )
            }
          />
          Notifications
        </label>
        <label>
          Helper path
          <input
            type="text"
            value={draft?.helperPath ?? ""}
            placeholder="Leave empty to use desksignal-messages.exe beside the app"
            onChange={(event) =>
              setDraft((current) => (current ? { ...current, helperPath: event.target.value } : current))
            }
          />
        </label>
        <p className="muted">Saved in {snapshot?.dataDir || "the DeskSignal data folder"}.</p>
        <div className="row">
          <button type="button" disabled={busy} onClick={() => void save()}>
            Save settings
          </button>
          <button type="button" className="secondary" disabled={busy} onClick={() => void notify()}>
            Test notification
          </button>
        </div>
        {saved ? <p className="muted">Saved.</p> : null}
        {notifyNote ? <p className="muted">{notifyNote}</p> : null}
      </section>

      {error ? <p className="error">{error}</p> : null}
    </main>
  );
}
