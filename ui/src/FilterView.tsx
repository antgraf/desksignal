import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type FilterStatus = {
  backend: string;
  hasTypesafeKey: boolean;
  localAvailable: boolean;
  queued: number;
  detail: string | null;
};

export function FilterView() {
  const [status, setStatus] = useState<FilterStatus | null>(null);
  const [key, setKey] = useState("");
  const [statusFailed, setStatusFailed] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (busy) return;
    let active = true;
    let timer: number;
    async function load() {
      try {
        const next = await invoke<FilterStatus>("filter_status");
        if (!active) return;
        setStatus(next);
        setStatusFailed(false);
      } catch {
        if (active) setStatusFailed(true);
      }
      if (active) timer = window.setTimeout(load, 2000);
    }
    void load();
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [busy]);

  async function updateKey(remove: boolean) {
    setBusy(true);
    setError(null);
    try {
      const next = remove
        ? await invoke<FilterStatus>("filter_clear_typesafe_key")
        : await invoke<FilterStatus>("filter_save_typesafe_key", { key: key.trim() });
      setStatus(next);
      setStatusFailed(false);
    } catch {
      setError(remove ? "Could not remove the TypeSafe API key." : "Could not save the TypeSafe API key.");
    } finally {
      setKey("");
      setBusy(false);
    }
  }

  async function openConsole() {
    setError(null);
    try {
      await invoke("open_typesafe_console");
    } catch {
      setError("Open https://console.typesafe.ai/keys in your browser to get a key.");
    }
  }

  return (
    <section className="card">
      <h2>Jev filtering</h2>
      <p className="muted">
        When AI filtering is enabled and no rule matches, DeskSignal sends the message directly to
        TypeSafe for Jev to classify. DeskSignal redacts detected codes and secrets, but sensitive details may remain.
      </p>
      {statusFailed ? <p role="alert" className="error">Could not check Jev status. Retrying…</p> : (
        <div role="status">
          {status?.hasTypesafeKey && <p>TypeSafe API key saved.</p>}
          {status?.detail && <p className="muted">{status.detail}</p>}
          {status && status.queued > 0 && (
            <p className="muted">
              Mail queued for Jev: {status.queued}.
              {status.backend === "cloud" && " With a saved key, the next mail sync retries eligible messages."}
            </p>
          )}
        </div>
      )}
      {error ? <p role="alert" className="error">{error}</p> : null}
      <label>
        TypeSafe API key
        <input
          type="password"
          autoComplete="off"
          disabled={busy}
          value={key}
          onChange={(event) => setKey(event.target.value)}
        />
      </label>
      <div className="row">
        <button type="button" disabled={busy || !key.trim()} onClick={() => void updateKey(false)}>
          Save TypeSafe key
        </button>
        <button type="button" className="secondary" disabled={busy || !status?.hasTypesafeKey} onClick={() => void updateKey(true)}>
          Remove TypeSafe key
        </button>
      </div>
      <p className="muted">
        <button type="button" className="link" onClick={() => void openConsole()}>Get a key from TypeSafe</button>.
        {" "}Windows Credential Manager stores your key. TypeSafe bills for usage.
        Advanced IMAP accounts use the classifier selected in Settings.
      </p>
    </section>
  );
}
