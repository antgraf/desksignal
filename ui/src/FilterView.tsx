import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type FilterStatus = {
  backend: string;
  hasGatewayKey: boolean;
  localAvailable: boolean;
  queued: number;
  detail: string | null;
};

type Settings = {
  launchAtLogin: boolean;
  notificationsEnabled: boolean;
  helperPath: string;
  classifierBackend: string;
  chatProvider: string;
  chatBaseUrl: string;
  chatModel: string;
  messagesRiskAcknowledged?: boolean;
};

export function FilterView({
  settings,
  onSettings,
}: {
  settings: Settings | null;
  onSettings: (settings: Settings) => void;
}) {
  const [status, setStatus] = useState<FilterStatus | null>(null);
  const [key, setKey] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function load() {
    try {
      setStatus(await invoke<FilterStatus>("filter_status"));
    } catch (err) {
      setError(String(err));
    }
  }

  useEffect(() => {
    void load();
    const timer = window.setInterval(() => void load(), 2000);
    return () => window.clearInterval(timer);
  }, []);

  async function saveKey() {
    setBusy(true);
    setError(null);
    try {
      setStatus(await invoke<FilterStatus>("filter_save_gateway_key", { key }));
      setKey("");
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  async function clearKey() {
    setBusy(true);
    setError(null);
    try {
      setStatus(await invoke<FilterStatus>("filter_clear_gateway_key"));
      setKey("");
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  async function setBackend(classifierBackend: string) {
    if (!settings) return;
    setBusy(true);
    setError(null);
    try {
      const latest = await invoke<{ settings: Settings }>("get_snapshot");
      const saved = await invoke<Settings>("save_app_settings", {
        settings: { ...latest.settings, classifierBackend },
      });
      onSettings(saved);
      await load();
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  const backend = settings?.classifierBackend ?? status?.backend ?? "cloud";

  return (
    <section className="card">
      <h2>Jev filtering</h2>
      <p className="muted">
        One-click rules run first. Messages that miss a rule are classified with TypeSafe Jev through
        Vercel AI Gateway. Codes and secrets are removed before anything is sent. The Gateway key stays
        in the OS secret store.
      </p>
      <p role="status">
        {status?.hasGatewayKey ? "Gateway key saved." : "No Gateway key yet. Rule-misses use rules only and wait in a queue."}
      </p>
      {status?.detail ? <p className="muted">{status.detail}</p> : null}
      {status && status.queued > 0 ? <p className="muted">{status.queued} message(s) queued for Jev.</p> : null}
      {error ? <p role="alert" className="error">{error}</p> : null}
      <label>
        AI Gateway key
        <input
          type="password"
          autoComplete="off"
          disabled={busy}
          value={key}
          onChange={(event) => setKey(event.target.value)}
        />
      </label>
      <div className="row">
        <button type="button" disabled={busy || !key.trim()} onClick={() => void saveKey()}>
          Save Gateway key
        </button>
        <button type="button" className="secondary" disabled={busy || !status?.hasGatewayKey} onClick={() => void clearKey()}>
          Remove Gateway key
        </button>
      </div>
      <label className="check">
        <input
          type="radio"
          name="classifier"
          checked={backend === "cloud"}
          disabled={busy}
          onChange={() => void setBackend("cloud")}
        />
        Cloud Jev (default)
      </label>
      <label className="check">
        <input
          type="radio"
          name="classifier"
          checked={backend === "local"}
          disabled={busy}
          onChange={() => void setBackend("local")}
        />
        Local classifier (not installed yet)
      </label>
      <p className="muted">
        Get a key from Vercel AI Gateway. Jev is billed by TypeSafe through the Gateway. DeskSignal does not
        log message bodies.
      </p>
    </section>
  );
}
