import type { CalendarEvent } from "./CalendarView";
import type { MailMessage } from "./MailView";
import { recipientLabel, type Conversation, type StoredEvent, type Threads } from "./Threads";
import type { Folder, Item } from "./workspaceModel";

export type Texts = {
  provider: string;
  status?: string;
  issue?: string;
  session: number;
  risk: boolean;
  read: boolean;
  reply: boolean;
  receive: boolean;
  events: StoredEvent[];
  threads: Threads;
  addRule: (sender: string, action: string) => Promise<void>;
};

export type LiveItem = Item & { stamp: number } & (
  | { kind: "mail"; data: MailMessage }
  | { kind: "incoming"; data: StoredEvent }
  | { kind: "thread"; data: Conversation }
  | { kind: "event"; data: CalendarEvent }
);

// List snippets, including plugin conversation summaries, may contain codes
// even when the source supplied no OTP field. Cover spaced and dashed groups.
export function mask(text: string) {
  return text.replace(/\d(?:[ -]?\d){3,}/g, "••••••");
}

export function localTime(value: string, full = false) {
  const date = new Date(value);
  if (!Number.isFinite(+date)) return value;
  const today = date.toDateString() === new Date().toDateString();
  return date.toLocaleString(undefined, {
    dateStyle: full ? "medium" : today ? undefined : "short", timeStyle: "short",
  });
}

export function liveItems(messages: MailMessage[], sms: Texts, events: CalendarEvent[]) {
  const mail = messages.map<LiveItem>(data => ({
    kind: "mail", data, id: "mail-" + data.uid, source: "Email", sender: data.sender,
    preview: mask([data.subject, data.snippet].filter(Boolean).join(" · ")),
    stamp: Date.parse(data.receivedAt), time: localTime(data.receivedAt), unread: false,
  }));
  const incoming = (sms.receive ? sms.events : []).map<LiveItem>(data => ({
    kind: "incoming", data, id: "incoming-" + data.id, source: "Text", sender: data.sender,
    provider: sms.provider, preview: mask(data.body), stamp: Date.parse(data.receivedAt),
    time: localTime(data.receivedAt), unread: false,
  }));
  // Thread times are localized display strings. Keep the provider's order.
  const threads = (sms.read ? sms.threads.conversations ?? [] : []).map<LiveItem>(data => ({
    kind: "thread", data, id: "thread-" + data.conversationId, source: "Text", sender: recipientLabel(data),
    provider: sms.provider, preview: mask(data.snippet), stamp: NaN, time: data.time, unread: data.unread,
  }));
  const agenda = events.map<LiveItem>(data => ({
    kind: "event", data, id: "event-" + data.id, source: "Event", sender: data.title,
    preview: data.description || "Primary calendar", stamp: Date.parse(data.start),
    time: localTime(data.start), unread: false,
  }));
  const day = new Date().toDateString();
  const today = [...mail, ...incoming].filter(item =>
    (item.kind === "mail" || item.kind === "incoming") &&
    item.data.action !== "silence" && new Date(item.stamp).toDateString() === day);
  const all = [...mail, ...incoming, ...threads, ...agenda];
  const nodes: Folder[] = [{ id: "today", label: "Today", items: today }];
  if (sms.read || sms.receive) {
    const groups: Folder[] = [];
    if (sms.read) {
      groups.push({ id: "texts-unread", label: "Unread", items: threads.filter(row => row.unread) },
        { id: "texts-read", label: "Read", items: threads.filter(row => !row.unread) });
    }
    if (sms.receive) groups.push({ id: "incoming", label: "Incoming", items: incoming });
    nodes.push({ id: "texts", label: "Texts", items: sms.read ? threads : incoming, children: groups, expanded: true });
  }
  nodes.push(
    { id: "mail", label: "Mail", items: mail },
    { id: "schedule", label: "Schedule", items: agenda, expanded: true, children: [
      { id: "upcoming", label: "Upcoming", items: agenda },
      { id: "reminders", label: "Reminders", items: [] },
    ] },
    { id: "assistant", label: "Assistant", items: [] },
    { id: "connections", label: "Connections", items: [] },
    { id: "rules", label: "Rules & filtering", items: [] },
    { id: "settings", label: "Settings", items: [] },
  );
  return { nodes, all, agenda, threads };
}
