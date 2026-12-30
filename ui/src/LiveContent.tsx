import { useEffect, useState } from "react";
import type { useMail } from "./MailView";
import { ConversationReader } from "./Threads";
import { Avatar } from "./Rows";
import { localTime, mask, type LiveItem, type Texts } from "./liveItems";

type Open = (item: LiveItem, reply?: boolean) => void;

function CopyCode({ code }: { code: string }) {
  const [state, setState] = useState<"idle" | "busy" | "copied" | "failed">("idle");
  useEffect(() => {
    if (state !== "copied") return;
    const timer = window.setTimeout(() => setState("idle"), 1500);
    return () => window.clearTimeout(timer);
  }, [state]);
  async function copy() {
    setState("busy");
    try {
      await navigator.clipboard.writeText(code);
      setState("copied");
    } catch {
      setState("failed");
    }
  }
  return <div className="copy-action">
    <button className="pc-button pc-primary" disabled={state === "busy"} onClick={() => void copy()}>Copy code</button>
    <span className="pc-meta" role="status">
      {state === "copied" && "Code copied."}
      {state === "failed" && "Copy failed. Try again."}
    </span>
  </div>;
}

export function QuickAction({ item, sms, open }: { item: LiveItem; sms: Texts; open: Open }) {
  if ((item.kind === "mail" || item.kind === "incoming") && item.data.otp) {
    return <CopyCode code={item.data.otp} />;
  }
  const reply = item.kind === "thread" && sms.reply;
  return <button className="pc-button" disabled={item.kind === "thread" && sms.threads.busy}
    onClick={() => open(item, reply)}>{reply ? "Reply" : "Open"}</button>;
}

type ReaderProps = {
  active: LiveItem;
  order: LiveItem[];
  title: string;
  back: () => void;
  open: Open;
  reply: boolean;
  mail: ReturnType<typeof useMail>;
  sms: Texts;
  threads: LiveItem[];
  showRules: () => void;
};

export function Reader({ active, order, title, back, open, reply, mail, sms, threads, showRules }: ReaderProps) {
  const index = order.findIndex(row => row.id === active.id);
  const [rule, setRule] = useState("");
  const match = active.kind === "incoming" && threads.find(row =>
    row.kind === "thread" && row.data.conversationId === active.data.conversationId);
  const busy = active.kind === "mail" ? mail.busy : sms.threads.busy;
  const addRule = active.kind === "mail" ? mail.addRule : sms.addRule;
  const next = order[index + 1];
  const prev = order[index - 1];
  return <div className="pc-reader">
    <div className="pc-nav">
      <button className="pc-link" onClick={back}>← {title}</button>
      <span className="pc-meta">{index + 1} of {order.length}</span>
      <button aria-label="Previous item" title="Previous item" disabled={!prev || sms.threads.busy} onClick={() => open(prev)}>‹</button>
      <button aria-label="Next item" title="Next item" disabled={!next || sms.threads.busy} onClick={() => open(next)}>›</button>
    </div>
    <div className="pc-heading">
      <Avatar item={active} />
      <div>
        <h1 tabIndex={-1}>{active.sender}</h1>
        <p className="pc-meta">{active.provider || active.source} · {active.kind === "thread" ? active.data.time :
          localTime(active.kind === "event" ? active.data.start : active.data.receivedAt, true)}</p>
      </div>
    </div>
    {active.kind === "thread" ? (
      <ConversationReader threads={sms.threads} recipient={active.data} provider={sms.provider}
        canReply={sms.reply} focusReply={reply} />
    ) : active.kind === "event" ? (
      <div className="pc-excerpt">
        <p className="pc-muted">Primary calendar · Local time</p>
        <p>{localTime(active.data.start, true)} – {localTime(active.data.end, true)}</p>
        <p className="snippet">{active.data.description}</p>
      </div>
    ) : (
      <div className="pc-excerpt">
        {active.kind === "mail" ? <>
          <p className="pc-muted">Email snippet · {mail.inbox?.email}</p>
          <h2>{active.data.otp ? mask(active.data.subject) : active.data.subject}</h2>
          <p className="snippet">{active.data.otp ? mask(active.data.snippet) : active.data.snippet}</p>
        </> : <p className="snippet">{active.data.otp ? mask(active.data.body) : active.data.body}</p>}
        {active.data.otp && <CopyCode code={active.data.otp} />}
        {active.kind === "incoming" && sms.read && <div className="pc-other">
          {match ? <button className="pc-button" disabled={busy} onClick={() => open(match)}>Open conversation with {match.sender}</button>
            : <>
              <button className="pc-button" disabled={busy} onClick={() => void sms.threads.list()}>Find conversation</button>
              {sms.threads.conversations && <span>Not in the loaded conversations.</span>}
            </>}
        </div>}
        <h2>Sender rules</h2>
        <p className="pc-muted">Current action · {active.data.action}
          {active.kind === "incoming" && active.data.filterSource && " · " + active.data.filterSource}
        </p>
        {rule ? <>
          <p>Apply “{rule === "silence" ? "Silence sender" : rule === "notify" ? "Always notify" : "Treat as code"}” to {active.sender}?</p>
          <div className="row">
            <button className="pc-button pc-primary" disabled={busy} onClick={() => {
              void addRule(active.sender, rule);
              setRule("");
            }}>Apply rule</button>
            <button className="pc-button" onClick={() => setRule("")}>Cancel</button>
          </div>
        </> : <div className="row">
          <button className="pc-button" disabled={busy} onClick={() => setRule("silence")}>Silence sender</button>
          <button className="pc-button" disabled={busy} onClick={() => setRule("notify")}>Always notify</button>
          {active.kind === "mail" && <button className="pc-button" disabled={busy} onClick={() => setRule("otp")}>Treat as code</button>}
        </div>}
        <button className="pc-link" onClick={showRules}>Manage rules →</button>
      </div>
    )}
  </div>;
}

export function Agenda({ agenda, status, open, navigate }: {
  agenda: LiveItem[]; status: string; open: Open; navigate: (id: string) => void;
}) {
  const [next, ...later] = agenda;
  return <div className="pc-context">
    <h2>Up next</h2>
    {status && <p className="pc-muted">{status}</p>}
    {next?.kind === "event" && <div className="pc-next">
      <strong>{localTime(next.data.start, true)}</strong>
      <h3>{next.sender}</h3>
      <p className="pc-muted">Until {localTime(next.data.end)}</p>
      <button className="pc-button" onClick={() => open(next)}>View event</button>
    </div>}
    {later.length > 0 && <h2>Later</h2>}
    {later.slice(0, 3).map(item =>
      <button className="pc-event" key={item.id} onClick={() => open(item)}>
        <span className="pc-meta">{item.time}</span>
        <span><strong>{item.sender}</strong></span>
      </button>)}
    <div className="pc-schedule">
      <button className="pc-link" onClick={() => navigate("schedule")}>Open schedule →</button>
    </div>
  </div>;
}
