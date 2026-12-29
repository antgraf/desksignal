import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type FilterStatus = {
  backend: string;
  hasGatewayKey: boolean;
  localAvailable: boolean;
  queued: number;
  detail: string | null;
};

export function FilterView() {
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

  return (
    <section className="card">
      <h2>Jev filtering</h2>
      <p className="muted">
        One-click rules run first. Messages enabled for AI filtering that miss a rule are classified with TypeSafe Jev through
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
      <p className="muted">
        Choose your classifier in Settings. Get a key from Vercel AI Gateway. Jev is billed by TypeSafe through the Gateway. DeskSignal does not
        log message bodies.
      </p>
    </section>
  );
}
