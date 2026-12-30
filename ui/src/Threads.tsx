import { invoke } from "@tauri-apps/api/core";
import { useLayoutEffect, useRef, useState } from "react";

export type StoredEvent = {
  id: number;
  conversationId: string;
  sender: string;
  body: string;
  source: string;
  receivedAt: string;
  otp: string | null;
  action: string;
  filterSource: string;
};

export type Conversation = {
  conversationId: string;
  name: string;
  snippet: string;
  unread: boolean;
  muted: boolean;
  time: string;
};

type SmsMessage = {
  messageId: string;
  outgoing: boolean;
  text: string;
  kind: string | null;
  status: string | null;
  time: string;
};

type Thread = {
  recipient: Conversation;
  selection: string;
  messages: SmsMessage[];
  reply: string;
  sendNote: string | null;
};

export function recipientLabel(item: Conversation) {
  return item.name.trim() || item.conversationId;
}

function sameRecipient(a: Conversation, b: Conversation) {
  return a.conversationId === b.conversationId && a.name === b.name;
}

export function useThreads(handle: string | undefined, busy: boolean, run: (action: () => Promise<void>) => Promise<void>) {
  const [conversations, setConversations] = useState<Conversation[] | null>(null);
  const [thread, setThread] = useState<Thread | null>(null);
  const [unconfirmed, setUnconfirmed] = useState(false);
  const [failed, setFailed] = useState(false);
  const session = useRef(0);
  const drafts = useRef(new Map<string, { name: string; reply: string }>());
  const { recipient, reply = "" } = thread ?? {};

  function clear() {
    ++session.current;
    drafts.current.clear();
    setConversations(null);
    setThread(null);
  }

  function edit(reply: string) {
    if (!thread || busy || unconfirmed) return;
    const { conversationId, name } = thread.recipient;
    if (reply) drafts.current.set(conversationId, { name, reply });
    else drafts.current.delete(conversationId);
    setThread({ ...thread, reply });
  }

  async function list() {
    if (!handle || busy) return;
    await run(async () => {
      const current = session.current;
      const next = await invoke<Conversation[]>("list_conversations", {handle});
      if (current !== session.current) return;
      if (recipient && !next.some(item => sameRecipient(item, recipient))) setThread(null);
      // Absence from a bounded list doesn't mean the conversation is gone.
      for (const item of next) {
        const saved = drafts.current.get(item.conversationId);
        if (saved && saved.name !== item.name) drafts.current.delete(item.conversationId);
      }
      setConversations(next);
    });
  }

  async function open(recipient: Conversation) {
    if (!handle || busy) return;
    const current = session.current;
    const { conversationId } = recipient;
    setThread(null);
    await run(async () => {
      const { messages, selection } = await invoke<{ messages: SmsMessage[]; selection: string }>("list_messages", { handle, conversationId });
      if (current === session.current) {
        setUnconfirmed(false);
        const saved = drafts.current.get(conversationId);
        const reply = saved?.name === recipient.name ? saved.reply : "";
        setThread({ recipient, selection, messages, reply, sendNote: null });
      }
    });
  }

  async function send() {
    if (!thread || !reply.trim() || !handle || busy || unconfirmed) return;
    const current = session.current;
    const { conversationId } = thread.recipient;
    await run(async () => {
      const result = await invoke<{ status: string }>("send_reply", { handle, selection: thread.selection, conversationId, text: reply });
      // Receipts can outlive their session. Only content-free warnings survive.
      setUnconfirmed(result.status === "unknown");
      if (result.status === "failed") setFailed(true);
      if (current !== session.current) return;
      if (result.status !== "failed") drafts.current.delete(conversationId);
      if (result.status === "unknown") {
        setThread({ ...thread, sendNote: null });
      } else {
        const sent = { ...thread, reply: result.status === "failed" ? reply : "", sendNote: `Send status: ${result.status}.` };
        setThread(sent);
        const { messages, selection } = await invoke<{ messages: SmsMessage[]; selection: string }>("list_messages", { handle, conversationId });
        if (current === session.current) setThread({ ...sent, selection, messages });
      }
    });
  }

  return { conversations, thread, busy, unconfirmed, failed, dismissFailure: () => setFailed(false),
    clear, edit, list, open, send };
}

export type Threads = ReturnType<typeof useThreads>;

export function ConversationReader({ threads, recipient, provider, canReply, focusReply }: {
  threads: Threads; recipient: Conversation; provider: string; canReply: boolean; focusReply: boolean;
}) {
  const { thread, busy, unconfirmed, edit, send } = threads;
  const list = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  const loaded = thread && sameRecipient(thread.recipient, recipient) ? thread : null;

  useLayoutEffect(() => {
    if (list.current) list.current.scrollTop = list.current.scrollHeight;
    if (focusReply && loaded && !busy) input.current?.focus();
  }, [loaded?.selection, focusReply, busy]);

  if (!loaded) return <p className="pc-empty">{busy ? "Loading conversation…" : "Conversation unavailable. Go back and refresh the list."}</p>;
  return <>
    <div className="pc-thread" ref={list}>
      {loaded.messages.map(message => (
        <div key={message.messageId} className={message.outgoing ? "pc-out" : ""}>
          <p>{message.text}</p>
          <span className="pc-meta">{message.outgoing ? "You" : "Them"} · {message.time}
            {message.outgoing && message.status && " · " + message.status}
          </span>
        </div>
      ))}
    </div>
    {loaded.sendNote && <p role="status">{loaded.sendNote}</p>}
    {canReply && <div className="pc-composer">
      <label className="pc-meta" htmlFor="reply">Reply to {recipientLabel(recipient)} · {provider}</label>
      <textarea ref={input} id="reply" rows={2} disabled={busy || unconfirmed}
        value={loaded.reply} onChange={e => edit(e.target.value)} />
      <div>
        <span className="pc-meta">{busy ? "Sending…" : "Check the recipient before sending."}</span>
        <button className="pc-button pc-primary" disabled={!loaded.reply.trim() || busy || unconfirmed}
          onClick={() => void send()}>Send reply</button>
      </div>
    </div>}
  </>;
}
