import { useEffect, useState, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import { Preferences, usePreferences, type Schema, type Settings } from "./Preferences";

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
      recipient: string;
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
  const preferences = usePreferences();
  const settings = preferences.values;
  const [schema, setSchema] = useState<Schema>();
  const [draft, setDraft] = useState("");
  const [key, setKey] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);
  const [saved, setSaved] = useState(false);

  const revision = useRef(0);
  async function command(name: string, args?: Record<string, unknown>) {
    const version = ++revision.current;
    const result = await invoke<AssistantSnapshot>(name, args);
    if (version === revision.current) setSnapshot(result);
    else if (name !== "assistant_snapshot") await command("assistant_snapshot");
  }

  async function load() {
    await command("assistant_snapshot");
    const app = await invoke<{ settings: Settings; schema: Schema }>("get_snapshot");
    setSchema(app.schema);
    preferences.replace(app.settings);
  }

  useEffect(() => {
    const refresh = () => void load().catch((err) => setError(String(err)));
    refresh();
    const stop = listen("settings-replaced", () => {
      setKey("");
      refresh();
    });
    const update = () => {
      setSnapshot(null);
      setCopied(false);
      void command("assistant_snapshot").catch(err => setError(String(err)));
    };
    const stopPlugins = listen("plugins-changed", update);
    window.addEventListener("focus", update);
    const stopClear = listen("assistant-cleared", () => {
      void command("assistant_snapshot").catch(err => setError(String(err)));
    });
    return () => {
      void stop.then(unlisten => unlisten());
      window.removeEventListener("focus", update);
      void stopPlugins.then(unlisten => unlisten());
      void stopClear.then(unlisten => unlisten());
    };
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
      await preferences.save();
      setSaved(true);
      window.setTimeout(() => setSaved(false), 1500);
      await load();
    });
  }

  async function saveKey() {
    await run(async () => {
      await command("assistant_save_key", { key });
      setKey("");
    });
  }

  async function clearKey() {
    await run(async () => {
      await command("assistant_clear_key");
      setKey("");
    });
  }

  async function send() {
    if (!draft.trim()) return;
    const text = draft;
    await run(async () => {
      try {
        await command("assistant_ask", { text });
        setDraft("");
      } catch (err) {
        await command("assistant_snapshot");
        throw err;
      }
    });
  }

  async function confirm(action: PendingAction) {
    await run(async () => {
      if (action.kind === "createEvent") {
        await command("assistant_confirm_event", { id: action.id });
      } else {
        await command("assistant_confirm_sms", { id: action.id });
      }
    });
  }

  async function dismiss(id: string) {
    await run(async () => {
      await command("assistant_dismiss", { id });
    });
  }

  function edit(id: string, value: string | boolean) {
    const patch: Settings = { [id]: value };
    if (id === "chatProvider" && settings) {
      const url = String(settings.chatBaseUrl);
      if (value === "ollama" && (!url.trim() || url.includes("api.openai.com"))) {
        patch.chatBaseUrl = "http://127.0.0.1:11434/v1";
      } else if (value === "cloud" && url.includes("127.0.0.1:11434")) {
        patch.chatBaseUrl = "";
      }
    }
    preferences.edit(patch);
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

      {schema && settings && <Preferences schema={schema} assistant values={settings} disabled={busy} onChange={edit} />}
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
                await command("assistant_clear");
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
          <p className="muted">Ask about recent mail, codes, or the calendar.</p>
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
              <div className="muted">{action.recipient} · {action.conversationId}</div>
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
