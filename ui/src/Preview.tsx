import { useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import { agenda, flatten, folders, messages, type Item, type PreviewProps } from "./previewModel";
import { PreviewCenter, PreviewContext } from "./PreviewContent";
import { PreviewTree } from "./PreviewTree";
import "./preview.css";

type Reading = { id: string; order: Item[]; scroll: number; reply: boolean };
type Layer = "menu" | "details";
const suggestion = "Would 15:30 work instead?";

export function Preview({ exit, texts }: { texts: boolean; exit: (settings: boolean) => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const center = useRef<HTMLElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const trigger = useRef<HTMLElement | null>(null);
  const [layer, setLayer] = useState<Layer>();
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
    const resize = () => setLayer(current =>
      window.innerWidth >= (current === "menu" ? 760 : 1080) ? undefined : current);
    window.addEventListener("resize", resize);
    return () => {
      window.removeEventListener("resize", resize);
      modal.close();
    };
  }, []);

  useLayoutEffect(() => {
    if (!layer) {
      trigger.current?.focus();
      trigger.current = null;
    }
    if (layer) dialog.current?.querySelector<HTMLButtonElement>("[data-open] button")?.focus();
  }, [layer]);

  function show(layer: Layer) {
    trigger.current = document.activeElement as HTMLElement;
    setLayer(layer);
  }

  function dismiss() {
    setLayer(undefined);
  }

  const focusRequest = useRef<{ selector: string; scroll: number } | null>(null);
  function focusBody(selector: string, scroll = 0) {
    focusRequest.current = { selector, scroll };
  }

  useLayoutEffect(() => {
    const request = focusRequest.current;
    if (!request || !center.current) return;
    focusRequest.current = null;
    center.current.scrollTop = request.scroll;
    center.current.querySelector<HTMLElement>(request.selector)?.focus();
  });

  function navigate(id: string) {
    setScope(id);
    setReading(undefined);
    setPending(false);
    setLayer(undefined);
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
    setLayer(undefined);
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
    setLayer(undefined);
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
    setLayer(undefined);
    requestAnimationFrame(() => {
      field.focus();
      field.setSelectionRange(position + suggestion.length, position + suggestion.length);
    });
  }

  function keyboard(event: KeyboardEvent) {
    if (event.key === "Escape" && layer) {
      event.preventDefault();
      dismiss();
    } else if (event.altKey && event.key === "ArrowLeft") {
      event.preventDefault();
      if (layer) dismiss();
      else back();
    } else if (event.ctrlKey && event.key.toLowerCase() === "k") {
      event.preventDefault();
      setLayer(undefined);
      if (layer) trigger.current = search.current;
      else search.current?.select();
    } else if (event.key === "F6") {
      event.preventDefault();
      const regions = [...dialog.current!.querySelectorAll<HTMLElement>("[data-region]")]
        .filter(region => region.offsetWidth && !region.inert);
      const index = regions.findIndex(region => region.contains(document.activeElement));
      const region = regions[(index + (event.shiftKey ? -1 : 1) + regions.length) % regions.length];
      const targets = region?.querySelectorAll<HTMLElement>("button:enabled:not([tabindex='-1']), input, h1");
      if (targets) [...targets].find(target => target.offsetWidth)?.focus();
    }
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
    <dialog ref={dialog} className="preview" aria-label="DeskSignal preview" onKeyDown={keyboard}
      onCancel={event => { event.preventDefault(); exit(false); }}>
      <header data-region inert={!!layer}>
        <button className="pv-menu" onClick={() => show("menu")}>☰ Menu</button>
        <div className="pv-brand">
          <svg width="32" height="32" viewBox="0 0 32 32" aria-hidden="true">
            <rect width="32" height="32" rx="9" fill="var(--primary)" />
            <path d="M8 8h16v16H8z M8 17h4l2 3 3-10 2 6h5" fill="none" stroke="var(--on-primary)" strokeWidth="1.6" />
          </svg>
          DeskSignal
        </div>
        <span className="pv-badge">Preview</span>
        <label className="pv-search">
          <svg width="21" height="21" viewBox="0 0 22 22" fill="none" stroke="currentColor" aria-hidden="true">
            <circle cx="14" cy="8" r="6" /><path d="M10 12L2 20" />
          </svg>
          <input type="search" ref={search} placeholder="Search all sources" aria-label="Search preview"
            value={query} onChange={event => {
              setQuery(event.target.value);
              setReading(undefined);
              setPending(false);
              center.current!.scrollTop = 0;
            }} />
          <kbd>Ctrl K</kbd>
        </label>
        <button className="pv-ask" onClick={() => navigate("assistant")}>Ask assistant</button>
        <button className="pv-details" onClick={() => show("details")}>Details</button>
        <button title="Exit preview and open Settings" aria-label="Settings" onClick={() => exit(true)}>⚙</button>
        <button title="Exit preview to use connected accounts" onClick={() => exit(false)}>Live controls</button>
      </header>
      {layer && <div className="pv-shade" onClick={dismiss} />}
      <nav data-region aria-label="Folders" data-open={layer === "menu" || undefined} inert={layer === "details"}>
        {layer === "menu" && <button className="pv-close" onClick={dismiss}>Close menu ×</button>}
        <PreviewTree nodes={nodes} selected={needle ? "" : scope} navigate={navigate}
          open={(item, group) => open(item, false, group)} />
      </nav>
      <main ref={center} data-region inert={!!layer}>
        {scope === "assistant" && !active && !needle ?
          <section className="pv-assistant">
            <h1 tabIndex={-1}>Assistant</h1>
            <p>Chat is unavailable in preview. Exit preview to use the assistant with your connected accounts.</p>
            <button onClick={() => exit(false)}>Exit preview</button>
          </section> :
          <PreviewCenter {...props} />}
      </main>
      <aside data-region aria-label="Details" data-open={layer === "details" || undefined} inert={layer === "menu"}>
        {layer === "details" && <button className="pv-close" onClick={dismiss}>Close details ×</button>}
        <PreviewContext {...props} />
      </aside>
      <footer><span>Preview · Sample data only</span><span>09:12　·　Local time</span></footer>
    </dialog>
  );
}
