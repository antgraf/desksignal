import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import type { useCalendar } from "./CalendarView";
import type { useMail } from "./MailView";
import type { ConnectionStatus, GmailStatus } from "./GoogleSetup";
import { useLayout, WorkspaceFrame } from "./WorkspaceFrame";
import { flatten, type Item } from "./workspaceModel";
import { liveItems, type LiveItem, type Texts } from "./liveItems";
import { Agenda, QuickAction, Reader } from "./LiveContent";
import { Rows } from "./Rows";
import { Preview } from "./Preview";
import "./workspace.css";

type Props = {
  mail: ReturnType<typeof useMail>;
  gmailStatus: GmailStatus;
  calendar: ReturnType<typeof useCalendar>;
  calendarStatus: ConnectionStatus;
  sms: Texts;
  connections: ReactNode;
  rules: ReactNode;
  settings: ReactNode;
  alerts: ReactNode;
  assistant: () => void;
};

type Reading = { id: string; order: string[]; reply: boolean; scroll: number; owner: string | number | null };

export function Workspace({ mail, gmailStatus, calendar, calendarStatus, sms, connections,
  rules, settings, alerts, assistant }: Props) {
  const layout = useLayout();
  const [scope, setScope] = useState("today");
  const [query, setQuery] = useState("");
  const [oldest, setOldest] = useState(false);
  const [reading, setReading] = useState<Reading>();
  const [preview, setPreview] = useState(false);
  const warned = useRef(false);
  const [now, setNow] = useState(() => new Date());

  useEffect(() => {
    const tick = () => setNow(new Date());
    const timer = window.setInterval(tick, 30000);
    window.addEventListener("focus", tick);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("focus", tick);
    };
  }, []);

  const connected = calendarStatus === "connected";
  const upcoming = connected ? calendar.events.filter(event => Date.parse(event.end) > +now) : [];
  const { nodes, all, agenda, threads } = liveItems(mail.inbox?.messages ?? [], sms, upcoming);
  const folders = flatten(nodes);
  const byId = new Map(all.map(item => [item.id, item]));
  const folder = folders.find(node => node.id === scope);
  const needle = query.trim().toLowerCase();
  const textList = !!folder && sms.read && scope.startsWith("texts");
  const page = needle ? "search" : scope;
  const schedule = page === "schedule" || page === "upcoming";
  const title = needle ? "Search results" : scope === "create" ? "New event" : folder?.label ?? "Texts";
  const items = needle ? all.filter(item => [item.sender, item.preview, item.source, item.provider ?? ""].some(field =>
    field.toLowerCase().includes(needle))) : (folder?.items ?? []).map(item => byId.get(item.id)!);
  const sortable = !needle && !textList && items.length > 1;
  if (sortable) items.sort((a, b) => (oldest ? 1 : -1) * (a.stamp - b.stamp));
  function owner(item: LiveItem) {
    if (item.kind === "mail") return mail.inbox?.email ?? null;
    if (item.kind === "event") return null;
    return sms.session;
  }
  const selected = reading && byId.get(reading.id);
  const active = selected && owner(selected) === reading?.owner ? selected : undefined;
  const order = reading?.order.flatMap(id => byId.get(id) ?? []) ?? [];

  // Clear cross-source searches on account changes. Keep a reader on an
  // unaffected source open, without retaining other sessions' navigation IDs.
  useLayoutEffect(() => {
    setReading(current => current && { ...current, order: [current.id] });
    setQuery("");
  }, [mail.inbox?.email, sms.session, connected]);
  useLayoutEffect(() => { warned.current = false; }, [sms.session]);
  useLayoutEffect(() => {
    if (reading && !active) setReading(undefined);
  }, [reading, active]);
  useLayoutEffect(() => {
    if (folder || scope === "create") return;
    // A search or agenda reader may belong to a different, still connected source.
    setScope("today");
    setOldest(false);
    if (!active) layout.focusBody("h1");
  }, [folder, scope, active]);

  function ask() {
    layout.dismiss();
    assistant();
  }

  function navigate(id: string) {
    if (id === "assistant") return ask();
    layout.dismiss();
    setScope(id);
    setQuery("");
    setReading(undefined);
    setOldest(id === "schedule" || id === "upcoming");
    layout.focusBody("h1");
    if (id.startsWith("texts") && sms.read && !sms.threads.conversations) void sms.threads.list();
  }

  function open(item: LiveItem, reply = false, group?: string) {
    if (item.kind === "thread") {
      if (sms.threads.busy) return;
      if (!warned.current && !window.confirm("Opening a conversation may mark it as read on the phone. Open this conversation?")) return;
      warned.current = true;
      void sms.threads.open(item.data);
    }
    if (group) navigate(group);
    let rows = group ? folders.find(node => node.id === group)!.items.map(row => row.id)
      : reading?.order ?? items.map(row => row.id);
    if (!rows.includes(item.id)) rows = (item.kind === "event" ? agenda : threads).map(row => row.id);
    setReading({ id: item.id, owner: owner(item), reply, order: rows,
      scroll: group ? 0 : reading?.scroll ?? layout.center.current?.scrollTop ?? 0 });
    layout.dismiss();
    layout.focusBody("h1");
  }

  function back() {
    if (reading) {
      setReading(undefined);
      layout.focusBody(items.some(row => row.id === reading.id)
        ? '[data-item-id="' + CSS.escape(reading.id) + '"]' : "h1", reading.scroll);
    } else if (query) {
      setQuery("");
    } else if (scope === "create") navigate("schedule");
  }

  function search(value: string) {
    setQuery(value);
    setReading(undefined);
    if (layout.center.current) layout.center.current.scrollTop = 0;
  }

  const calendarInfo = calendar.loading ? "Loading calendar…" : calendar.agendaError ? "Could not load events."
    : !connected ? "Calendar · " + calendarStatus : !agenda.length ? "No upcoming events loaded." : "";
  const noSources = !mail.inbox && !sms.read && !sms.receive && !connected;
  const textInfo = textList && !sms.threads.conversations
    ? sms.threads.busy ? "Loading conversations…" : "List conversations to try again." : "";
  const goConnect = <button className="pc-button pc-primary" onClick={() => navigate("connections")}>Connect a source</button>;
  const subheading = page === "today" ? now.toLocaleDateString(undefined, { dateStyle: "full" })
    : page === "search" ? (sms.read || sms.receive
      ? "Only loaded mail, text summaries and upcoming events. Message codes are masked."
      : "Only loaded mail and upcoming events. Message codes are masked.")
    : page === "mail" ? mail.status
    : schedule ? "Primary calendar · Local time"
    : page === "incoming" ? "Recent incoming texts on this device"
    : textList ? "Opening a conversation can mark it as read on the phone." : "";
  const content = page === "rules" ? rules :
    page === "settings" ? settings : page === "reminders" ? calendar.remindersList :
    page === "create" ? connected || calendar.pending ? calendar.form : goConnect : null;

  return <>
    <div hidden={preview}>
    <WorkspaceFrame layout={layout} nodes={nodes} selected={scope} query={query}
      onSearch={search} navigate={navigate} open={(item: Item, group) => open(byId.get(item.id)!, false, group)}
      back={back} assistant={ask} settings={() => navigate("settings")}
      details={<Agenda agenda={agenda} status={calendarInfo} open={open} navigate={navigate} />}
      footer={<button className="source-status" onClick={() => navigate("connections")}>
        <span>Gmail · {gmailStatus === "saved" ? "awaiting sync" : gmailStatus}</span>
        <span>Calendar · {calendar.agendaError ? "sync failed" : calendarStatus}</span>
        {sms.status && <span>Texts · {sms.status}</span>}
      </button>}>
      <div className="workspace-alerts">
        {alerts}
        {page !== "connections" && sms.issue && <p role="alert">{sms.issue}</p>}
        {page !== "connections" && sms.risk &&
          <button className="pc-link" onClick={() => navigate("connections")}>Review Google Messages account risk →</button>}
        {page !== "connections" && mail.error && <p role="alert">{mail.error}</p>}
        {(schedule || page === "create" || page === "reminders" || page === "connections") && calendar.feedback}
        {calendar.pending && page !== "create" &&
          <button className="pc-link" onClick={() => navigate("create")}>Event saved · Resolve local reminder →</button>}
      </div>
      {active ? (
        <Reader key={active.id} active={active} order={order} title={title} back={back} open={open}
          reply={!!reading?.reply} mail={mail} sms={sms} threads={threads} showRules={() => navigate("rules")} />
      ) : (
        <div className="pc-list">
          <div className="pc-heading">
            <div>
              <h1 tabIndex={-1}>{title}</h1>
              {subheading && <p className="pc-muted">{subheading}</p>}
            </div>
            {sortable && <select className="pc-button" aria-label="Sort by time" value={oldest ? "old" : "new"}
              onChange={event => setOldest(event.target.value === "old")}>
              <option value="new">Newest first</option>
              <option value="old">Oldest first</option>
            </select>}
          </div>
          {page === "today" && <div className="pc-other">
            {noSources ? <>{goConnect}<span>Connect Gmail or Calendar to get started.</span></>
              : <span className="pc-muted">Today's messages from loaded sources · Silenced items excluded</span>}
            {connected && <button className="pc-link compact-agenda" onClick={() => layout.show("details")}>View agenda →</button>}
          </div>}
          {page === "mail" && <div className="pc-other">
            {mail.inbox ? <button className="pc-button" disabled={mail.busy} onClick={() => void mail.refresh()}>Refresh mail</button> : goConnect}
            {mail.inbox?.detail && <span>{mail.inbox.detail}</span>}
          </div>}
          {page !== "search" && textList && <div className="pc-other">
            <button className="pc-button" disabled={sms.threads.busy} onClick={() => void sms.threads.list()}>List conversations</button>
            {sms.receive && <button className="pc-link" onClick={() => navigate("incoming")}>View incoming →</button>}
          </div>}
          {(schedule || page === "reminders") && <div className="pc-other">
            {connected && <button className="pc-button pc-primary" onClick={() => navigate("create")}>New event</button>}
            {!connected && schedule && goConnect}
            <button className="pc-button" disabled={calendar.loading || calendar.busy} onClick={() => void calendar.refresh()}>Refresh calendar</button>
            {schedule && <button className="pc-link" onClick={() => navigate("reminders")}>Local reminders →</button>}
          </div>}
          {page === "create" && <button className="pc-link" onClick={back}>← Schedule</button>}
          {page === "connections" ? null : content ? <div className="panels">
            {content}
            {page === "settings" && <button className="pc-button" onClick={() => setPreview(true)}>Preview workspace</button>}
          </div> : <>
            {!items.length && !(page === "today" && noSources) && <p className="pc-empty pc-muted">
              {schedule ? calendarInfo : textInfo || (!folder && !needle ? "Texts unavailable. Check Connections." :
                page === "search" ? "No matching loaded items." : "No messages to show in this view.")}
            </p>}
            <Rows items={items} open={open} action={item => <QuickAction item={item} sms={sms} open={open} />} />
          </>}
        </div>
      )}
      {/* Keep the shared Google sign-in and its pending consent alive across navigation. */}
      <div hidden={page !== "connections" || !!active} className="connection-panel">
        <div className="panels">{connections}</div>
      </div>
    </WorkspaceFrame>
    </div>
    {preview && <Preview key={String(sms.read || sms.receive)} texts={sms.read || sms.receive} exit={settings => {
      setPreview(false);
      if (settings) navigate("settings");
    }} />}
  </>;
}
