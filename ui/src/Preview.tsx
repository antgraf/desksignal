import { useLayoutEffect, useRef, useState } from "react";
import { agenda, folders, messages, type PreviewProps } from "./previewModel";
import { PreviewCenter, PreviewContext } from "./PreviewContent";
import { flatten, type Item } from "./workspaceModel";
import { WorkspaceFrame, useLayout } from "./WorkspaceFrame";

type Reading = { id: string; order: Item[]; scroll: number; reply: boolean };
const suggestion = "Would 15:30 work instead?";

export function Preview({ exit, texts }: { texts: boolean; exit: (settings: boolean) => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const layout = useLayout();
  const { center, show, dismiss, focusBody } = layout;
  const [mailbox, setMailbox] = useState(() => messages.filter(m => texts || m.source !== "Text"));
  const [scope, setScope] = useState("today");
  const [query, setQuery] = useState("");
  const [oldest, setOldest] = useState(false);
  const [reading, setReading] = useState<Reading>();
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [pending, setPending] = useState(false);

  const nodes = folders(mailbox);
  const all = [...mailbox, ...agenda];
  const active = all.find(item => item.id === reading?.id);
  const folder = flatten(nodes).find(node => node.id === scope)!;
  const needle = query.trim().toLowerCase();
  const results = needle ? all.filter(item =>
    [item.sender, item.preview, item.source].some(field => field.toLowerCase().includes(needle))) : folder.items;
  const items = [...results].sort((a, b) => (oldest ? 1 : -1) * a.time.localeCompare(b.time));
  const draft = active ? drafts[active.id] ?? "" : "";

  useLayoutEffect(() => {
    const modal = dialog.current!;
    modal.showModal();
    return () => modal.close();
  }, []);

  function navigate(id: string) {
    setScope(id);
    setReading(undefined);
    setPending(false);
    dismiss();
    setQuery("");
    setOldest(id === "schedule");
    focusBody("h1");
  }

  function open(item: Item, reply = false, group?: string) {
    if (group) navigate(group);
    const groupItems = group && flatten(nodes).find(node => node.id === group)?.items;
    const order = groupItems || reading?.order || items;
    setReading({
      id: item.id, reply,
      order: order.some(row => row.id === item.id) ? order : agenda,
      scroll: group ? 0 : reading?.scroll ?? center.current!.scrollTop,
    });
    dismiss();
    setPending(false);
    setMailbox(previous => previous.map(row => row.id === item.id ? { ...row, unread: false } : row));
    focusBody(reply ? "textarea" : "h1");
  }

  function back() {
    if (!reading) return;
    const index = reading.order.findIndex(row => row.id === reading.id);
    const candidates = [...reading.order.slice(index), ...reading.order.slice(0, index).reverse()];
    const next = candidates.find(row => items.some(item => item.id === row.id));
    setReading(undefined);
    setPending(false);
    dismiss();
    focusBody(next ? '[data-item-id="' + next.id + '"]' : "h1", reading.scroll);
  }

  function setDraft(text: string) {
    if (active) setDrafts(previous => ({ ...previous, [active.id]: text }));
  }

  function insertSuggestion() {
    const field = center.current?.querySelector("textarea");
    if (!field) return;
    const position = field.selectionStart;
    setDraft(draft.slice(0, position) + suggestion + draft.slice(position));
    setPending(false);
    dismiss();
    requestAnimationFrame(() => {
      field.focus();
      field.setSelectionRange(position + suggestion.length, position + suggestion.length);
    });
  }

  const props: PreviewProps = {
    active, items, title: needle ? "Search results" : folder.label,
    order: reading?.order ?? [], reply: !!reading?.reply,
    otherUnread: nodes[1].items.length - nodes[0].items.length,
    oldest, toggleSort: () => setOldest(!oldest),
    open, navigate, back, draft, setDraft,
    toggleRead: () => setMailbox(mailbox.map(item => item.id === active?.id ? { ...item, unread: !item.unread } : item)),
    showDetails: () => show("details"), closeDetails: dismiss,
    suggestionPending: pending, suggest: () => draft ? setPending(true) : insertSuggestion(),
    cancelSuggestion: () => setPending(false), insertSuggestion,
  };

  return (
    <dialog ref={dialog} className="demo" aria-label="DeskSignal preview"
      onCancel={event => { event.preventDefault(); exit(false); }}>
      <WorkspaceFrame layout={layout} nodes={nodes} selected={scope} query={query}
        onSearch={value => {
          setQuery(value);
          setReading(undefined);
          setPending(false);
          center.current!.scrollTop = 0;
        }}
        navigate={navigate} open={(item, group) => open(item, false, group)}
        back={back} assistant={() => navigate("assistant")} settings={() => exit(true)} exit={() => exit(false)}
        details={<PreviewContext {...props} />}
        footer={<><span>Preview · Sample data only</span><span>09:12　·　Local time</span></>}>
        {scope === "assistant" && !active && !needle ?
          <section className="pv-assistant">
            <h1 tabIndex={-1}>Assistant</h1>
            <p>Chat is unavailable in preview. Exit preview to use the assistant with your connected accounts.</p>
            <button onClick={() => exit(false)}>Exit preview</button>
          </section> :
          <PreviewCenter {...props} />}
      </WorkspaceFrame>
    </dialog>
  );
}
