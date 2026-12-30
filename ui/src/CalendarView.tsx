import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { ConnectionStatus } from "./GoogleSetup";

type CalendarStatus = {
  provider: string;
  hasClient: boolean;
  connected: boolean;
  detail: string | null;
};

export type CalendarEvent = {
  id: string;
  calendarId: string;
  title: string;
  description: string;
  start: string;
  end: string;
  htmlLink: string | null;
};

type CalendarReminder = {
  id: number;
  provider: string;
  eventId: string;
  title: string;
  fireAt: string;
  firedAt: string | null;
};

const SETUP_LINKS = [
  {
    label: "Create or pick a Google Cloud project",
    url: "https://console.cloud.google.com/projectcreate",
  },
  {
    label: "Enable the Google Calendar API",
    url: "https://console.cloud.google.com/apis/library/calendar-json.googleapis.com",
  },
  {
    label: "Configure the OAuth consent screen",
    url: "https://console.cloud.google.com/auth/overview",
  },
  {
    label: "Create a Desktop OAuth client",
    url: "https://console.cloud.google.com/auth/clients",
  },
  {
    label: "Google desktop OAuth guide",
    url: "https://developers.google.com/identity/protocols/oauth2/native-app",
  },
] as const;

function localInputToRfc3339(value: string): string {
  const date = new Date(value);
  const offsetMin = -date.getTimezoneOffset();
  const sign = offsetMin >= 0 ? "+" : "-";
  const abs = Math.abs(offsetMin);
  const hh = String(Math.floor(abs / 60)).padStart(2, "0");
  const mm = String(abs % 60).padStart(2, "0");
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}:00${sign}${hh}:${mm}`;
}

export function useCalendar({ manualSetup, revision, onStatus }: {
  manualSetup: boolean; revision: number; onStatus: (status: ConnectionStatus) => void;
}) {
  const [status, setStatus] = useState<CalendarStatus | null>(null);
  const [events, setEvents] = useState<CalendarEvent[]>([]);
  const [reminders, setReminders] = useState<CalendarReminder[]>([]);
  const [clientId, setClientId] = useState("");
  const [clientSecret, setClientSecret] = useState("");
  const [title, setTitle] = useState("");
  const [description, setDescription] = useState("");
  const [start, setStart] = useState("");
  const [end, setEnd] = useState("");
  const [minutesBefore, setMinutesBefore] = useState("10");
  const [pending, setPending] = useState<{ event: CalendarEvent; reminderMinutes: number } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!manualSetup) {
      setClientId("");
      setClientSecret("");
    }
  }, [manualSetup]);

  // A slow agenda must never repopulate the workspace after an account change.
  const generation = useRef(0);
  const [loading, setLoading] = useState(false);
  const [agendaError, setAgendaError] = useState(false);

  function clearAccount() {
    ++generation.current;
    setStatus(null);
    setEvents([]);
    setTitle("");
    setDescription("");
    setStart("");
    setEnd("");
    setLoading(false);
    setAgendaError(false);
    onStatus("checking");
  }

  async function readStatus(current: number) {
    try {
      const next = await invoke<CalendarStatus>("calendar_status");
      if (current !== generation.current) return;
      setStatus(next);
      if (!next.connected) setPending(null);
      onStatus(next.connected ? "connected" : "disconnected");
      return next;
    } catch (err) {
      if (current !== generation.current) return;
      setStatus(null);
      setEvents([]);
      onStatus("unavailable");
      throw err;
    }
  }

  async function loadStatus() {
    const current = ++generation.current;
    setLoading(true);
    setAgendaError(false);
    try {
      const next = await readStatus(current);
      if (!next) return;
      if (next.connected) {
        try {
          const listed = await invoke<CalendarEvent[]>("list_calendar_events");
          if (current === generation.current) setEvents(listed);
        } catch (err) {
          if (current !== generation.current) return;
          setAgendaError(true);
          setEvents([]);
          setError(String(err));
        }
      } else {
        setEvents([]);
      }
      if (current !== generation.current) return;
      const stored = await invoke<CalendarReminder[]>("list_calendar_reminders");
      if (current === generation.current) setReminders(stored);
    } catch (err) {
      if (current === generation.current) setError(String(err));
    } finally {
      if (current === generation.current) setLoading(false);
    }
  }

  useEffect(() => {
    clearAccount();
    setError(null);
    setNote(null);
    void loadStatus();
    return () => { ++generation.current; };
  }, [revision]);

  async function run(action: () => Promise<void>) {
    setBusy(true);
    setNote(null);
    setError(null);
    try {
      await action();
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  async function openSetupLink(url: string) {
    await run(async () => {
      await invoke("open_google_setup_link", { url });
    });
  }

  async function refreshAfterFailure() {
    setStatus(null);
    setNote(null);
    setEvents([]);
    const current = await readStatus(++generation.current);
    if (current?.connected) {
      setNote("Calendar is connected. Verify the active Google account before creating events.");
    }
  }

  async function saveClient() {
    await run(async () => {
      clearAccount();
      try {
        await invoke("save_calendar_client", { clientId, clientSecret });
      } catch (err) {
        await refreshAfterFailure();
        throw err;
      }
      setClientSecret("");
      setNote("Google OAuth client saved in the secret store.");
      await loadStatus();
    });
  }

  async function connect() {
    await run(async () => {
      clearAccount();
      setNote("Finish Google sign-in in the browser, then return here.");
      try {
        await invoke("connect_google_calendar");
      } catch (err) {
        await refreshAfterFailure();
        throw err;
      }
      setEvents([]);
      setPending(null);
      setNote("Google Calendar is connected.");
      await loadStatus();
    });
  }

  async function disconnect() {
    await run(async () => {
      clearAccount();
      try {
        await invoke("disconnect_google_calendar");
      } catch (err) {
        await refreshAfterFailure();
        throw err;
      }
      setPending(null);
      setNote("Google Calendar is disconnected.");
      await loadStatus();
    });
  }

  async function createEvent() {
    await run(async () => {
      const reminderMinutes = Number(minutesBefore);
      if (!minutesBefore.trim() || !Number.isInteger(reminderMinutes) || reminderMinutes < 0 || reminderMinutes > 10080) {
        throw new Error("Enter a whole number of reminder minutes from 0 to 10080.");
      }
      const { event, reminderScheduled } = await invoke<{ event: CalendarEvent; reminderScheduled: boolean }>("create_calendar_event", {
        title,
        description,
        start: localInputToRfc3339(start),
        end: localInputToRfc3339(end),
        reminderMinutes,
      });
      if (reminderScheduled) {
        setNote(`Created “${event.title}”. A local reminder is scheduled.`);
      } else {
        setPending({ event, reminderMinutes });
      }
      setTitle("");
      setDescription("");
      await loadStatus();
    });
  }

  async function retryReminder() {
    if (!pending) return;
    await run(async () => {
      await invoke("retry_calendar_reminder", pending);
      setPending(null);
      setNote(`Scheduled the reminder for “${pending.event.title}”.`);
      setReminders(await invoke<CalendarReminder[]>("list_calendar_reminders"));
    });
  }

  const showCalendar = manualSetup || status?.connected;
  const connection = showCalendar && (
    <section className="card" id="calendar">
      <h2>Google Calendar</h2>
      <p className="muted">Use Schedule to create an event on your primary calendar and keep a local reminder.</p>
      <p>
        {status?.connected ? "Connected" : "Not connected"}
        {manualSetup && (status?.hasClient ? " · OAuth client saved" : " · OAuth client needed")}
      </p>
      {status?.detail ? <p className="muted">{status.detail}</p> : null}
      {manualSetup && <details open>
        <summary>Advanced Calendar setup</summary>
      <div className="setup">
        <p>Set up Google Calendar access:</p>
        <ol>
          <li>
            Open{" "}
            <button type="button" className="link" disabled={busy} onClick={() => void openSetupLink(SETUP_LINKS[0].url)}>
              {SETUP_LINKS[0].label}
            </button>
            .
          </li>
          <li>
            Open{" "}
            <button type="button" className="link" disabled={busy} onClick={() => void openSetupLink(SETUP_LINKS[1].url)}>
              {SETUP_LINKS[1].label}
            </button>{" "}
            for that project.
          </li>
          <li>
            Open{" "}
            <button type="button" className="link" disabled={busy} onClick={() => void openSetupLink(SETUP_LINKS[2].url)}>
              {SETUP_LINKS[2].label}
            </button>
            . Choose External, add your Google account as a test user, and save.
          </li>
          <li>
            Open{" "}
            <button type="button" className="link" disabled={busy} onClick={() => void openSetupLink(SETUP_LINKS[3].url)}>
              {SETUP_LINKS[3].label}
            </button>
            . Create credentials, choose <strong>Desktop app</strong>, then copy the client ID and client secret.
          </li>
          <li>Paste them below, save the Google client, then connect.</li>
        </ol>
        <p className="muted">
          DeskSignal stores the client and tokens in the OS secret store. More detail:{" "}
          <button type="button" className="link" disabled={busy} onClick={() => void openSetupLink(SETUP_LINKS[4].url)}>
            {SETUP_LINKS[4].label}
          </button>
          .
        </p>
      </div>
      <label>
        OAuth client ID
        <input
          type="text"
          value={clientId}
          placeholder={status?.hasClient ? "Saved. Paste again to replace." : "….apps.googleusercontent.com"}
          onChange={(event) => setClientId(event.target.value)}
        />
      </label>
      <label>
        OAuth client secret
        <input
          type="password"
          value={clientSecret}
          placeholder="Leave empty to keep the secret for the same client ID."
          onChange={(event) => setClientSecret(event.target.value)}
        />
      </label>
      <div className="row">
        <button type="button" disabled={busy || !clientId.trim()} onClick={() => void saveClient()}>
          Save Google client
        </button>
        <button type="button" disabled={busy || !status?.hasClient} onClick={() => void connect()}>
          Connect Google Calendar
        </button>
      </div>
      </details>}
      <div className="row">
        <button type="button" className="secondary" disabled={busy || !status?.connected} onClick={() => void disconnect()}>
          Disconnect
        </button>
      </div>
    </section>
  );
  const form = (
    <section className="card">
      <h2>Event details</h2>
      <p className="muted">Primary Google calendar · Local time ({Intl.DateTimeFormat().resolvedOptions().timeZone})</p>
      <label>
        Title
        <input type="text" value={title} disabled={!status?.connected || busy} onChange={(event) => setTitle(event.target.value)} />
      </label>
      <label>
        Description
        <input
          type="text"
          value={description}
          disabled={!status?.connected || busy}
          onChange={(event) => setDescription(event.target.value)}
        />
      </label>
      <label>
        Start
        <input
          type="datetime-local"
          value={start}
          disabled={!status?.connected || busy}
          onChange={(event) => setStart(event.target.value)}
        />
      </label>
      <label>
        End
        <input
          type="datetime-local"
          value={end}
          disabled={!status?.connected || busy}
          onChange={(event) => setEnd(event.target.value)}
        />
      </label>
      <label>
        Local reminder, minutes before
        <input
          type="text"
          value={minutesBefore}
          disabled={!status?.connected || busy}
          onChange={(event) => setMinutesBefore(event.target.value)}
        />
      </label>
      <div className="row">
        <button
          type="button"
          disabled={busy || !!pending || !status?.connected || !title.trim() || !start || !end}
          onClick={() => void createEvent()}
        >
          Create event and reminder
        </button>
      </div>
      {pending && (
        <>
          <p role="alert">Google created “{pending.event.title}”, but the local reminder could not be saved.
            Retry before closing the app. This will only save the reminder.</p>
          <button type="button" disabled={busy} onClick={() => void retryReminder()}>Retry local reminder</button>
          <button type="button" disabled={busy} onClick={() => setPending(null)}>Continue without reminder</button>
        </>
      )}
    </section>
  );
  const remindersList = (
    <section className="card">
      <h2>Local reminders</h2>
      <p className="muted">Saved on this PC across calendar connections.</p>
      {reminders.length === 0 ? <p className="muted">No local reminders yet.</p> : null}
      <ul className="list">
        {reminders.map((reminder) => (
          <li key={reminder.id}>
            <strong>{reminder.title}</strong>
            <div className="muted">
              {reminder.firedAt ? `Notified at ${reminder.firedAt}` : `Fires at ${reminder.fireAt}`}
            </div>
          </li>
        ))}
      </ul>
    </section>
  );
  const feedback = <>
    {note && <p role="status">{note}</p>}
    {error && <p className="error" role="alert">{error}</p>}
  </>;
  return { connection, feedback, remindersList, form, events, loading, busy, agendaError, pending,
    refresh: () => run(loadStatus) };
}
