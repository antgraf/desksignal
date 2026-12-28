import { useLayoutEffect, useRef, useState } from "react";
import { agenda, type Item, type PreviewProps } from "./previewModel";
import "./preview-content.css";

function Avatar({ item }: { item: Item }) {
  const initials = item.sender.split(" ").slice(0, 2).map(part => part[0]).join("");
  return <span className="pc-avatar" data-tone={item.id} aria-hidden="true">{initials}</span>;
}

function CopyCode() {
  const [copied, setCopied] = useState(false);
  return (
    <>
      <button className="pc-button pc-primary" title="Simulate copying a code" onClick={() => setCopied(true)}>
        {copied ? "Copied (demo)" : "Copy code"}
      </button>
      <span role="status" className="pc-hidden">
        {copied && "Code copied in preview only. Clipboard unchanged."}
      </span>
    </>
  );
}

function ItemList({ title, items, oldest, toggleSort, open, otherUnread, navigate }: PreviewProps) {
  const today = title === "Today";
  return (
    <div className="pc-list">
      <div className="pc-heading">
        <div>
          <h1 tabIndex={-1}>{title}</h1>
          <p className="pc-muted" aria-live="polite">
            Wednesday, May 12 · {items.length} {today
              ? items.length === 1 ? "needs attention" : "need attention"
              : items.length === 1 ? "item" : "items"}
          </p>
        </div>
        <select className="pc-button" aria-label="Sort by time" value={oldest ? "old" : "new"} onChange={toggleSort}>
          <option value="new">Newest first</option>
          <option value="old">Oldest first</option>
        </select>
      </div>
      {items.length === 0 && <p className="pc-empty">{today ? "Nothing needs attention." : "No items in this preview."}</p>}
      <ul className="pc-rows" onKeyDown={event => {
        if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
        const row = (event.target as HTMLElement).closest("li");
        const next = event.key === "ArrowDown" ? row?.nextElementSibling : row?.previousElementSibling;
        event.preventDefault();
        next?.querySelector<HTMLButtonElement>("[data-item-id]")?.focus();
      }}>
        {items.map(item => (
          <li className="pc-row" key={item.id}>
            <button className="pc-body" data-item-id={item.id} onClick={() => open(item)}>
              <span className="pc-dot">{item.unread && <span className="pc-hidden">Unread</span>}</span>
              <Avatar item={item} />
              <span className="pc-summary">
                <span><strong>{item.sender}</strong> <span className="pc-meta">{item.source}</span></span>
                <span>{item.preview}</span>
              </span>
              <span className="pc-meta">{item.time}</span>
            </button>
            {item.id === "bank" ? <CopyCode /> :
              <button className="pc-button" onClick={() => open(item, item.source === "Text")}>
                {item.source === "Text" ? "Reply" : "Open"}
              </button>}
          </li>
        ))}
      </ul>
      {today && (
        <div className="pc-other">
          <span className="pc-muted">{otherUnread} other unread {otherUnread === 1 ? "message" : "messages"}</span>
          <button className="pc-link" onClick={() => navigate("unread")}>View all unread →</button>
        </div>
      )}
    </div>
  );
}

function Thread({ active, draft, setDraft }: PreviewProps & { active: Item }) {
  const thread = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = thread.current!;
    el.scrollTop = el.scrollHeight;
  }, [active.id]);
  return (
    <>
      <div className="pc-thread" ref={thread} key={active.id}>
        <p className="pc-meta">Today</p>
        {active.id === "maya" && (
          <>
            <div><p>Are we still on for this afternoon?</p><span className="pc-meta">08:42</span></div>
            <div className="pc-out"><p>Yes, I’ve got the notes ready.</p><span className="pc-meta">08:45</span></div>
          </>
        )}
        <div><p>{active.preview}</p><span className="pc-meta">{active.time}</span></div>
      </div>
      <div className="pc-composer">
        <label className="pc-meta" htmlFor="pc-draft">Reply to {active.sender}</label>
        <textarea id="pc-draft" value={draft} onChange={event => setDraft(event.target.value)} rows={2} />
        <div>
          <span className="pc-meta">Sending disabled in preview</span>
          <button className="pc-button pc-primary" disabled>Send text</button>
        </div>
      </div>
    </>
  );
}

function Reader(props: PreviewProps & { active: Item }) {
  const { active, order, back, title, open, toggleRead, showDetails } = props;
  const index = order.findIndex(item => item.id === active.id);
  const number = active.id === "maya" ? "+1 202 555 0146" : "+1 202 555 0121";
  return (
    <div className="pc-reader">
      <div className="pc-nav">
        <button className="pc-link" onClick={back}>← {title}</button>
        <span className="pc-meta">{index + 1} of {order.length}</span>
        <button title="Previous item" aria-label="Previous item" disabled={index <= 0} onClick={() => open(order[index - 1])}>‹</button>
        <button title="Next item" aria-label="Next item" disabled={index >= order.length - 1} onClick={() => open(order[index + 1])}>›</button>
      </div>
      <div className="pc-heading">
        <Avatar item={active} />
        <div>
          <h1 tabIndex={-1}>{active.sender}</h1>
          <p className="pc-meta">{active.source} · {active.source === "Text" ? number : active.time}</p>
        </div>
        {active.source !== "Event" &&
          <button className="pc-button" onClick={toggleRead}>Mark {active.unread ? "read" : "unread"}</button>}
      </div>
      {active.id === "maya" &&
        <button className="pc-button pc-inline" onClick={showDetails}>15:00 conflict · View details</button>}
      {active.source === "Text" ? <Thread {...props} /> :
        <div className="pc-excerpt">
          <p className="pc-muted">{active.source === "Event" ? "Wednesday, May 12 · Local time" : "Email snippet"}</p>
          <p>{active.preview}</p>
          {active.id === "bank" && <CopyCode />}
        </div>}
    </div>
  );
}

export function PreviewCenter(props: PreviewProps) {
  return props.active ? <Reader {...props} active={props.active} /> : <ItemList {...props} />;
}

function Agenda({ open }: PreviewProps) {
  const next = agenda[0];
  return (
    <>
      <h2>Up next</h2>
      <div className="pc-next">
        <strong>In 18 minutes</strong>
        <h3>{next.sender}</h3>
        <p>{next.time}</p>
        <p className="pc-muted">{next.preview}</p>
        <button className="pc-button" onClick={() => open(next)}>View event</button>
      </div>
      <h2>Later today</h2>
      {agenda.slice(1, 4).map(event => {
        const [start, end] = event.time.split(" – ");
        return (
          <button className="pc-event" key={event.id} onClick={() => open(event)}>
            <span className="pc-meta">{start}</span>
            <span><strong>{event.sender}</strong><span className="pc-muted">Until {end}</span></span>
          </button>
        );
      })}
    </>
  );
}

function Conflict({ suggest, suggestionPending, cancelSuggestion, insertSuggestion }: PreviewProps) {
  return (
    <>
      <h2>Proposed time</h2>
      <h3>Today at 15:00</h3>
      <p className="pc-muted">From Maya’s last text · Local time</p>
      <div className="pc-clash">
        <strong>Time conflict</strong>
        <h3>Design review</h3>
        <p>14:30 – 15:30</p>
      </div>
      <h2>Next opening</h2>
      <p className="pc-muted">15:30 – 16:00 · Preview calendar</p>
      <div className="pc-suggestion">
        {suggestionPending && <p role="status">Would 15:30 work instead?</p>}
        <button className="pc-button" onClick={suggestionPending ? insertSuggestion : suggest}>
          {suggestionPending ? "Insert at cursor" : "Suggest 15:30"}
        </button>
        {suggestionPending && <button className="pc-link" onClick={cancelSuggestion}>Cancel</button>}
      </div>
      {!suggestionPending && <p className="pc-muted">Inserts a draft reply</p>}
    </>
  );
}

export function PreviewContext(props: PreviewProps) {
  const { active, navigate } = props;
  return (
    <div className="pc-context">
      {active?.id === "maya" ? <Conflict {...props} /> : <Agenda {...props} />}
      <div className="pc-schedule">
        <button className="pc-link" onClick={() => navigate("schedule")}>Open schedule →</button>
      </div>
      {active && active.source !== "Event" && (
        <>
          <h2>Why here?</h2>
          <p>{active.id === "maya" ? "Request for a time change" : active.id === "bank" ? "Verification code" : active.category ?? "Message"}</p>
          <p className="pc-muted">{active.source} · {active.sender}</p>
        </>
      )}
    </div>
  );
}
