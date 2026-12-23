import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type Settings = {
  launchAtLogin: boolean;
  notificationsEnabled: boolean;
  helperPath: string;
};

type HelperSnapshot = {
  running: boolean;
  state: string;
  version: string | null;
  detail: string | null;
  helperPath: string | null;
  trayLabel: string;
};

type Snapshot = {
  settings: Settings;
  helper: HelperSnapshot;
  launchAtLogin: boolean;
  dataDir: string;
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

  async function load() {
    try {
      const next = await invoke<Snapshot>("get_snapshot");
      setSnapshot(next);
      setDraft((current) => current ?? next.settings);
      setError(null);
    } catch (err) {
      setError(String(err));
    }
  }

  useEffect(() => {
    void load();
    const timer = window.setInterval(() => void load(), 1500);
    return () => window.clearInterval(timer);
  }, []);

  async function refresh() {
    try {
      const helper = await invoke<HelperSnapshot>("refresh_status");
      setSnapshot((current) => (current ? { ...current, helper } : current));
      setError(null);
    } catch (err) {
      setError(String(err));
    }
  }

  async function save() {
    if (!draft) return;
    try {
      const settings = await invoke<Settings>("save_app_settings", { settings: draft });
      setDraft(settings);
      setSaved(true);
      setError(null);
      window.setTimeout(() => setSaved(false), 1500);
      await load();
    } catch (err) {
      setError(String(err));
    }
  }

  async function notify() {
    try {
      await invoke("test_notification");
      setError(null);
    } catch (err) {
      setError(String(err));
    }
  }

  const helper = snapshot?.helper;
  const stateLabel = helper ? (STATE_TEXT[helper.state] ?? helper.state) : "Starting";

  return (
    <main>
      <header>
        <h1>DeskSignal</h1>
        <p className="muted">Tray skeleton. SMS sign-in, reading, and sending come in the next milestone.</p>
      </header>

      <section className="card">
        <h2>Messages helper</h2>
        <div className="state">{stateLabel}</div>
        <p className="muted">{helper?.trayLabel ?? "DeskSignal"}</p>
        <p>Version: {helper?.version ?? "unknown"}</p>
        <p className="muted">Helper: {helper?.helperPath ?? "not found"}</p>
        {helper?.detail ? <p className="muted">{helper.detail}</p> : null}
        <div className="row">
          <button type="button" onClick={() => void refresh()}>
            Refresh status
          </button>
        </div>
      </section>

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
          <button type="button" onClick={() => void save()}>
            Save settings
          </button>
          <button type="button" className="secondary" onClick={() => void notify()}>
            Test notification
          </button>
        </div>
        {saved ? <p className="muted">Saved.</p> : null}
      </section>

      {error ? <p className="error">{error}</p> : null}
    </main>
  );
}
