export type Item = {
  id: string;
  sender: string;
  source: "Email" | "Text" | "Event";
  preview: string;
  time: string;
  unread: boolean;
  category?: string;
};

export type PreviewProps = {
  title: string;
  items: Item[];
  active?: Item;
  order: Item[];
  otherUnread: number;
  oldest: boolean;
  toggleSort: () => void;
  open: (item: Item, reply?: boolean) => void;
  reply: boolean;
  back: () => void;
  toggleRead: () => void;
  navigate: (id: string) => void;
  draft: string;
  setDraft: (text: string) => void;
  showDetails: () => void;
  closeDetails: () => void;
  suggest: () => void;
  suggestionPending: boolean;
  cancelSuggestion: () => void;
  insertSuggestion: () => void;
};

function message(id: string, sender: string, time: string, preview: string, category?: string): Item {
  return { id, sender, time, preview, category, source: category ? "Email" : "Text", unread: true };
}

export const messages = [
  message("bank", "Harbor Bank", "09:11", "Verification code ••••••", "Important"),
  message("maya", "Maya Chen", "09:08", "Can we move our call to 3 today?"),
  message("northline", "Northline", "08:56", "Platform change for tonight’s train", "Important"),
  message("leo", "Leo Park", "08:31", "Could you send the final deck?"),
  message("ana", "Ana Ruiz", "08:15", "Revised quote for approval", "Important"),
  message("studio", "Studio Notes", "08:12", "This week in design", "Other"),
  message("library", "City Library", "08:07", "Your hold is ready", "Notifications"),
  message("post", "Parcel Post", "08:01", "Out for delivery", "Notifications"),
  message("gym", "Eastside Gym", "07:55", "Class booking confirmed", "Notifications"),
  message("prints", "Ink House", "07:51", "Your prints have shipped", "Notifications"),
  message("museum", "Art Museum", "07:43", "Summer exhibitions", "Other"),
  message("store", "Corner Store", "07:21", "Receipt for your purchase", "Notifications"),
  message("cloud", "Cloud Drive", "07:02", "Backup complete", "Notifications"),
];

export const agenda: Item[] = [
  ["team", "Team check-in", "09:30 – 10:00", "Conference room B"],
  ["budget", "Budget review", "11:00 – 11:45", "Conference room A"],
  ["lunch", "Lunch with Leo", "12:30 – 13:30", "Station Café"],
  ["review", "Design review", "14:30 – 15:30", "Studio"],
].map(([id, sender, time, preview]) => ({ id, sender, time, preview, source: "Event", unread: false }));

export type Folder = { id: string; label: string; items: Item[]; children?: Folder[]; expanded?: boolean };

function grouped(id: string, label: string, items: Item[], expanded = false): Folder {
  return { id, label, items, expanded, children: [true, false].map(unread => ({
    id: id + (unread ? "-unread" : "-read"), label: unread ? "Unread" : "Read",
    items: items.filter(item => item.unread === unread), expanded: unread,
  })) };
}

export function folders(items: Item[]): Folder[] {
  const mail = items.filter(item => item.source === "Email");
  const unread = items.filter(item => item.unread);
  return [
    { id: "today", label: "Today", items: unread.filter(item => item.source === "Text" || item.category === "Important") },
    { id: "unread", label: "All unread", items: unread },
    ...(items.some(item => item.source === "Text") ? [grouped("texts", "Texts", items.filter(item => item.source === "Text"), true)] : []),
    grouped("voicemail", "Voicemail", []),
    { id: "mail", label: "Mail", items: mail, expanded: true,
      children: ["Important", "Notifications", "Travel", "Other"].map(category =>
        grouped(category, category, mail.filter(item =>
          category === "Travel" ? item.id === "northline" : item.category === category), category === "Important")) },
    { id: "schedule", label: "Schedule", items: agenda },
    { id: "assistant", label: "Assistant", items: [] },
  ];
}

export function flatten(nodes: Folder[]): Folder[] {
  return nodes.flatMap(node => [node, ...flatten(node.children ?? [])]);
}
