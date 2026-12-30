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

function draftKey(item: Conversation) {
  return JSON.stringify([item.conversationId, item.name]);
}

export function useThreads(handle: string | undefined, busy: boolean, run: (action: () => Promise<void>) => Promise<void>) {
  const [conversations, setConversations] = useState<Conversation[] | null>(null);
  const [thread, setThread] = useState<Thread | null>(null);
  const [unconfirmed, setUnconfirmed] = useState(false);
  const session = useRef(0);
  const drafts = useRef(new Map<string, string>());
  const { recipient, reply = "" } = thread ?? {};

  function clear() {
    ++session.current;
    drafts.current.clear();
    setConversations(null);
    setThread(null);
  }

  function edit(reply: string) {
    if (!thread || busy || unconfirmed) return;
    drafts.current.set(draftKey(thread.recipient), reply);
    setThread({ ...thread, reply });
  }

  async function list() {
    if (!handle || busy) return;
    await run(async () => {
      const current = session.current;
      const next = await invoke<Conversation[]>("list_conversations", {handle});
      if (current !== session.current) return;
      if (recipient && !next.some(item =>
        item.name === recipient.name && item.conversationId === recipient.conversationId
      )) setThread(null);
      const valid = new Set(next.map(draftKey));
      for (const key of drafts.current.keys()) if (!valid.has(key)) drafts.current.delete(key);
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
        setThread({ recipient, selection, messages, reply: drafts.current.get(draftKey(recipient)) ?? "", sendNote: null });
      }
    });
  }

  async function send() {
    if (!thread || !reply.trim() || !handle || busy || unconfirmed) return;
    const current = session.current;
    const { conversationId } = thread.recipient;
    await run(async () => {
      const result = await invoke<{ status: string }>("send_reply", { handle, selection: thread.selection, conversationId, text: reply });
      // Even if the helper stopped mid-send, keep a content-free warning visible.
      setUnconfirmed(result.status === "unknown");
      if (current !== session.current) return;
      drafts.current.delete(draftKey(thread.recipient));
      if (result.status === "unknown") {
        setThread({ ...thread, sendNote: null });
      } else {
        const sent = { ...thread, reply: "", sendNote: `Send status: ${result.status}.` };
        setThread(sent);
        const { messages, selection } = await invoke<{ messages: SmsMessage[]; selection: string }>("list_messages", { handle, conversationId });
        if (current === session.current) setThread({ ...sent, selection, messages });
      }
    });
  }

  return { conversations, thread, busy, unconfirmed, clear, edit, list, open, send };
}

export type Threads = ReturnType<typeof useThreads>;

export function ConversationReader({ threads, recipient, canReply, focusReply }: {
  threads: Threads; recipient: Conversation; canReply: boolean; focusReply: boolean;
}) {
  const { thread, busy, unconfirmed, edit, send } = threads;
  const list = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  const loaded = thread && draftKey(thread.recipient) === draftKey(recipient) ? thread : null;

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
          <span className="pc-meta">{message.outgoing ? "You" : "Them"} · {message.time}</span>
        </div>
      ))}
    </div>
    {loaded.sendNote && <p role="status">{loaded.sendNote}</p>}
    {canReply && <div className="pc-composer">
      <label className="pc-meta" htmlFor="reply">Reply to {recipient.name}</label>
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
