import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

type Settings = {
  launchAtLogin: boolean;
  notificationsEnabled: boolean;
  helperPath: string;
  classifierBackend: string;
  chatProvider: string;
  chatBaseUrl: string;
  chatModel: string;
};

type VisibleMessage = {
  role: string;
  content: string;
};

type PendingAction =
  | {
      kind: "createEvent";
      id: string;
      title: string;
      description: string;
      start: string;
      end: string;
      reminderMinutes: number;
    }
  | {
      kind: "sendSms";
      id: string;
      conversationId: string;
      accountPath: string;
      text: string;
    };

type AssistantSnapshot = {
  messages: VisibleMessage[];
  pending: PendingAction[];
  surfacedOtp: {
    source: string;
    sender: string;
    code: string;
    receivedAt: string;
  } | null;
  status: {
    provider: string;
    baseUrl: string;
    model: string;
    hasChatKey: boolean;
    ready: boolean;
    detail: string | null;
  };
};

export function AssistantView({ compact = false }: { compact?: boolean }) {
  const [snapshot, setSnapshot] = useState<AssistantSnapshot | null>(null);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [draft, setDraft] = useState("");
  const [key, setKey] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);
  const [saved, setSaved] = useState(false);

  async function load() {
    const next = await invoke<AssistantSnapshot>("assistant_snapshot");
    setSnapshot(next);
    const app = await invoke<{ settings: Settings }>("get_snapshot");
    setSettings(app.settings);
  }

  useEffect(() => {
    const refresh = () => void load().catch((err) => setError(String(err)));
    refresh();
    const stop = listen("settings-replaced", () => {
      setKey("");
      refresh();
    });
    return () => { void stop.then(unlisten => unlisten()); };
  }, []);

  async function run(action: () => Promise<void>) {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  async function saveChatSettings() {
    if (!settings) return;
    await run(async () => {
      const latest = await invoke<{ settings: Settings }>("get_snapshot");
      const next = await invoke<Settings>("save_app_settings", {
        settings: {
          ...latest.settings,
          chatProvider: settings.chatProvider,
          chatBaseUrl: settings.chatBaseUrl,
          chatModel: settings.chatModel,
        },
      });
      setSettings(next);
      setSaved(true);
      window.setTimeout(() => setSaved(false), 1500);
      await load();
    });
  }

  async function saveKey() {
    await run(async () => {
      setSnapshot(await invoke<AssistantSnapshot>("assistant_save_key", { key }));
      setKey("");
    });
  }

  async function clearKey() {
    await run(async () => {
      setSnapshot(await invoke<AssistantSnapshot>("assistant_clear_key"));
      setKey("");
    });
  }

  async function send() {
    if (!draft.trim()) return;
    const text = draft;
    await run(async () => {
      try {
        setSnapshot(await invoke<AssistantSnapshot>("assistant_ask", { text }));
        setDraft("");
      } catch (err) {
        setSnapshot(await invoke<AssistantSnapshot>("assistant_snapshot"));
        throw err;
      }
    });
  }

  async function confirm(action: PendingAction) {
    await run(async () => {
      if (action.kind === "createEvent") {
        setSnapshot(await invoke<AssistantSnapshot>("assistant_confirm_event", { id: action.id }));
      } else {
        setSnapshot(await invoke<AssistantSnapshot>("assistant_confirm_sms", { id: action.id }));
      }
    });
  }

  async function dismiss(id: string) {
    await run(async () => {
      setSnapshot(await invoke<AssistantSnapshot>("assistant_dismiss", { id }));
    });
  }

  function setProvider(chatProvider: string) {
    setSettings((current) => {
      if (!current) return current;
      const chatBaseUrl =
        chatProvider === "ollama" &&
        (!current.chatBaseUrl.trim() || current.chatBaseUrl.includes("api.openai.com"))
          ? "http://127.0.0.1:11434/v1"
          : chatProvider === "cloud" && current.chatBaseUrl.includes("127.0.0.1:11434")
            ? ""
            : current.chatBaseUrl;
      return { ...current, chatProvider, chatBaseUrl };
    });
  }

  const status = snapshot?.status;

  return (
    <section className="card">
      <h2>Assistant</h2>
      <p className="muted">
        Chat uses an OpenAI-compatible endpoint. Ollama is optional. Codes are removed before anything
        is sent to the model. Creating an event or sending a text waits for you to confirm.
      </p>
      {status?.detail ? <p className="muted">{status.detail}</p> : null}
      {error ? <p role="alert" className="error">{error}</p> : null}

      <label className="check">
        <input
          type="radio"
          name="chat-provider"
          checked={(settings?.chatProvider ?? "cloud") === "cloud"}
          disabled={busy}
          onChange={() => setProvider("cloud")}
        />
        OpenAI-compatible cloud
      </label>
      <label className="check">
        <input
          type="radio"
          name="chat-provider"
          checked={settings?.chatProvider === "ollama"}
          disabled={busy}
          onChange={() => setProvider("ollama")}
        />
        Ollama (local)
      </label>
      <label>
        Base URL
        <input
          type="text"
          value={settings?.chatBaseUrl ?? ""}
          placeholder="https://api.openai.com/v1 or another compatible URL"
          disabled={busy}
          onChange={(event) =>
            setSettings((current) => (current ? { ...current, chatBaseUrl: event.target.value } : current))
          }
        />
      </label>
      <label>
        Model id
        <input
          type="text"
          value={settings?.chatModel ?? ""}
          placeholder="Model id from your provider"
          disabled={busy}
          onChange={(event) =>
            setSettings((current) => (current ? { ...current, chatModel: event.target.value } : current))
          }
        />
      </label>
      <div className="row">
        <button type="button" disabled={busy || !settings} onClick={() => void saveChatSettings()}>
          Save chat settings
        </button>
      </div>
      {saved ? <p className="muted">Saved.</p> : null}
      <label>
        Chat API key
        <input
          type="password"
          autoComplete="off"
          value={key}
          disabled={busy}
          onChange={(event) => setKey(event.target.value)}
        />
      </label>
      <p className="muted">
        {status?.hasChatKey ? "Chat key saved in the OS secret store." : "Cloud chat needs a key. Ollama can run without one."}
      </p>
      <div className="row">
        <button type="button" disabled={busy || !key.trim()} onClick={() => void saveKey()}>
          Save chat key
        </button>
        <button type="button" className="secondary" disabled={busy || !status?.hasChatKey} onClick={() => void clearKey()}>
          Remove chat key
        </button>
        {!compact ? null : (
          <button
            type="button"
            className="secondary"
            disabled={busy}
            onClick={() =>
              void run(async () => {
                setSnapshot(await invoke<AssistantSnapshot>("assistant_clear"));
              })
            }
          >
            New chat
          </button>
        )}
      </div>

      <div className="transcript">
        {snapshot?.messages.length ? (
          snapshot.messages.map((message, index) => (
            <p key={`${message.role}-${index}`} className={message.role === "user" ? "outgoing" : "incoming"}>
              <span className="muted">{message.role === "user" ? "You" : "Assistant"}</span>
              <br />
              {message.content}
            </p>
          ))
        ) : (
          <p className="muted">Ask about recent mail, texts, codes, or the calendar.</p>
        )}
      </div>

      {snapshot?.surfacedOtp ? (
        <div className="incoming">
          <strong>One-time code from {snapshot.surfacedOtp.sender}</strong>
          <div className="row">
            <span className="otp">{snapshot.surfacedOtp.code}</span>
            <button
              type="button"
              disabled={busy}
              onClick={() => {
                void navigator.clipboard.writeText(snapshot.surfacedOtp!.code).then(() => {
                  setCopied(true);
                  window.setTimeout(() => setCopied(false), 1500);
                });
              }}
            >
              Copy code
            </button>
          </div>
          {copied ? <p role="status" className="muted">Code copied.</p> : null}
        </div>
      ) : null}

      {snapshot?.pending.map((action) => (
        <div key={action.id} className="incoming">
          {action.kind === "createEvent" ? (
            <>
              <strong>Create event?</strong>
              <div>{action.title}</div>
              <div className="muted">
                {action.start} → {action.end}
              </div>
            </>
          ) : (
            <>
              <strong>Send SMS?</strong>
              <div>{action.text}</div>
              <div className="muted">Conversation {action.conversationId}</div>
            </>
          )}
          <div className="row">
            <button type="button" disabled={busy} onClick={() => void confirm(action)}>
              Confirm
            </button>
            <button type="button" className="secondary" disabled={busy} onClick={() => void dismiss(action.id)}>
              Dismiss
            </button>
          </div>
        </div>
      ))}

      <label>
        Message
        <input
          type="text"
          value={draft}
          disabled={busy}
          onChange={(event) => setDraft(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") void send();
          }}
        />
      </label>
      <div className="row">
        <button type="button" disabled={busy || !draft.trim()} onClick={() => void send()}>
          Send
        </button>
      </div>
    </section>
  );
}
