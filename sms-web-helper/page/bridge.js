// Runs inside messages.google.com before any page script.
// Host -> page: {id, method, params}. Page -> host: {event, ...} or {id, result|error}.
(() => {
  'use strict';
  if (window.top !== window || location.origin !== 'https://messages.google.com') return;
  const host = window.chrome?.webview;
  if (!host || window.__deskSignalBridge) return;
  window.__deskSignalBridge = true;

  // Every selector that depends on Google's markup lives here.
  const SEL = {
    welcome: '[data-e2e-welcome-page-container]',
    listRoot: '[data-e2e-conversations-list], mws-conversations-list',
    listItem: 'mws-conversation-list-item',
    listLink: 'a[data-e2e-conversation], a[href*="/conversations/"]',
    name: '[data-e2e-conversation-name]',
    snippet: '[data-e2e-conversation-snippet], mws-conversation-snippet',
    time: 'mws-relative-timestamp',
    phoneOffline: '[data-e2e-phone-no-connection-banner]',
    dialog: 'mat-dialog-container, [role="dialog"], [role="alertdialog"]',
    message: 'mws-message-wrapper[msg-id]',
    messageText: '.text-msg',
    messageTextFallback: '[data-e2e-text-message-content]',
    messageTime: 'mws-absolute-timestamp',
    messagesLoading: '[data-e2e-messages-list-loading-spinner]',
    compose: '[data-e2e-message-input-box]',
    composeReadonly: '[data-e2e-compose-readonly]',
    sendButton: 'button[data-e2e-send-text-button], mws-message-send-button button',
    contactInput: '[data-e2e-contact-input]',
    header: '[data-e2e-header-title], [data-e2e-conversation-header]',
  };
  const DIALOG_TEXT = {
    paused: /paused from inactivity/i,
    in_use_elsewhere: /open in more than one tab or browser|use google messages .*here\?/i,
  };
  const LAYOUT_TIMEOUT_MS = 45_000;
  const LIST_FALLBACK_DELAY_MS = 2_500;
  const DUPLICATE_WINDOW_MS = 15_000;

  const post = message => host.postMessage(message);
  const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
  const squash = text => (text ?? '').replace(/[\s\u200b\u00a0]+/g, ' ').trim();
  const textOf = element => squash(element?.innerText ?? element?.textContent);
  const digits = text => (text ?? '').replace(/\D/g, '');

  class BridgeError extends Error {
    constructor(code, message, extra) { super(message); this.code = code; this.extra = extra; }
  }

  async function waitFor(check, timeoutMs, code, message) {
    const deadline = Date.now() + timeoutMs;
    for (;;) {
      const value = check();
      if (value) return value;
      if (Date.now() > deadline) throw new BridgeError(code, message);
      await sleep(100);
    }
  }

  // ---- Incoming messages: the client's own notifications ----

  const recent = []; // {conversationId, text, source, at}
  const remember = entry => {
    recent.push({ ...entry, at: Date.now() });
    while (recent.length && Date.now() - recent[0].at > DUPLICATE_WINDOW_MS) recent.shift();
  };
  const takeRecent = (conversationId, text, source) => {
    // List snippets can be shortened, so either text may be a prefix of the other.
    const index = recent.findIndex(r => r.conversationId === conversationId && r.source === source &&
      Date.now() - r.at < DUPLICATE_WINDOW_MS && (r.text.startsWith(text) || text.startsWith(r.text)));
    return index >= 0 ? recent.splice(index, 1)[0] : null;
  };

  function emitMessage(conversationId, from, text, source) {
    remember({ conversationId, text: squash(text), source });
    post({ event: 'message', conversationId, from, text, source, receivedAt: new Date().toISOString() });
  }

  function onNotification(title, options) {
    const match = /^cid:(.+)$/.exec(options?.tag ?? '');
    if (!match) return;
    const text = options.body ?? '';
    if (takeRecent(match[1], squash(text), 'list')) return;
    emitMessage(match[1], String(title).replace(/ \u2022 \d+ new$/, ''), text, 'notification');
  }

  // The notifications are consumed here, so Windows shows no second toast and
  // the page never depends on the real permission.
  class CapturedNotification extends EventTarget {
    static permission = 'granted';
    static maxActions = 2;
    static async requestPermission(callback) { callback?.('granted'); return 'granted'; }
    constructor(title, options = {}) {
      super();
      this.title = title;
      Object.assign(this, { body: options.body ?? '', tag: options.tag ?? '', data: options.data ?? null });
      onNotification(title, options);
    }
    close() { this.dispatchEvent(new Event('close')); }
  }
  window.Notification = CapturedNotification;
  if (window.ServiceWorkerRegistration) {
    ServiceWorkerRegistration.prototype.showNotification = async (title, options) => onNotification(title, options);
  }
  if (window.Permissions) {
    const query = Permissions.prototype.query;
    Permissions.prototype.query = function (descriptor) {
      return descriptor?.name === 'notifications'
        ? Promise.resolve(Object.assign(new EventTarget(), { name: 'notifications', state: 'granted', onchange: null }))
        : query.call(this, descriptor);
    };
  }

  // ---- Conversation list: backup for messages the client does not notify about ----

  function readListItem(item) {
    const link = item.querySelector(SEL.listLink);
    const id = /\/conversations\/([^/?#]+)/.exec(link?.getAttribute('href') ?? '')?.[1];
    if (!id || id === 'new') return null;
    return {
      conversationId: decodeURIComponent(id),
      name: textOf(item.querySelector(SEL.name)),
      snippet: textOf(item.querySelector(SEL.snippet)),
      unread: link.getAttribute('data-e2e-is-unread') === 'true',
      muted: link.getAttribute('data-e2e-is-muted') === 'true',
      time: textOf(item.querySelector(SEL.time)),
    };
  }
  const readList = () => [...document.querySelectorAll(SEL.listItem)].map(readListItem).filter(Boolean);

  // Survives the page reloads used to recover a paused session. Stores hashes, not message text.
  const SEEN_KEY = 'deskSignal.seen';
  const hash = text => { let h = 5381; for (const c of text) h = ((h * 33) ^ c.codePointAt(0)) >>> 0; return h.toString(36); };
  let seen = (() => { try { return new Map(JSON.parse(sessionStorage.getItem(SEEN_KEY) ?? 'null') ?? []); } catch { return new Map(); } })();
  let baselineReady = seen.size > 0;
  let scrolling = false;

  function scanList() {
    const items = readList();
    if (!items.length) return;
    let changed = false;
    for (const item of items) {
      const key = hash(item.snippet);
      if (seen.get(item.conversationId) === key) continue;
      const known = seen.has(item.conversationId);
      seen.set(item.conversationId, key);
      changed = true;
      // Older threads appear as the list scrolls; only unread ones can be new.
      if (!baselineReady || !item.unread || !item.snippet || (!known && scrolling)) continue;
      setTimeout(() => {
        if (!takeRecent(item.conversationId, item.snippet, 'notification')) {
          emitMessage(item.conversationId, item.name, item.snippet, 'list');
        }
      }, LIST_FALLBACK_DELAY_MS);
    }
    baselineReady = true;
    if (changed) sessionStorage.setItem(SEEN_KEY, JSON.stringify([...seen]));
  }

  // ---- State ----

  let state = null;
  let unknownSince = Date.now();

  function detectState() {
    for (const dialog of document.querySelectorAll(SEL.dialog)) {
      const text = textOf(dialog);
      for (const [name, pattern] of Object.entries(DIALOG_TEXT)) if (pattern.test(text)) return name;
    }
    if (document.querySelector(SEL.welcome) || /\/welcome$/.test(location.pathname)) return 'signed_out';
    if (/\/(authentication|pair|onboarding|postSignIn)$/.test(location.pathname)) return 'pairing';
    if (document.querySelector(SEL.phoneOffline)) return 'phone_offline';
    if (document.querySelector(SEL.listItem)) return 'ready';
    return null;
  }

  function updateState() {
    let next = detectState();
    if (next) unknownSince = Date.now();
    else next = Date.now() - unknownSince > LAYOUT_TIMEOUT_MS ? 'layout_changed' : state ?? 'loading';
    if (next === state) return;
    state = next;
    post({ event: 'state', state });
  }

  // ---- Threads ----

  const basePath = () => /^\/web(?:\/u\/\d+)?/.exec(location.pathname)?.[0] ?? '/web';
  const inThread = id => location.pathname === `${basePath()}/conversations/${encodeURIComponent(id)}`;

  function navigate(path) {
    history.pushState(null, '', basePath() + path);
    window.dispatchEvent(new PopStateEvent('popstate', { state: null }));
  }

  // Leaving the thread keeps new messages unread and guarantees the next
  // operation never sees the previous conversation's compose box.
  async function closeThread() {
    if (!/\/conversations$/.test(location.pathname)) navigate('/conversations');
    await waitFor(() => !document.querySelector(`${SEL.compose}, ${SEL.message}`), 10_000,
      'layout_changed', 'The previous conversation did not close.');
  }

  async function openConversation(id) {
    await closeThread();
    const link = [...document.querySelectorAll(SEL.listItem)]
      .find(item => readListItem(item)?.conversationId === id)?.querySelector(SEL.listLink);
    if (link) link.click(); else navigate(`/conversations/${encodeURIComponent(id)}`);
    await waitFor(() => inThread(id), 10_000, 'not_found', 'The conversation did not open.');
    await waitFor(() => document.querySelector(`${SEL.compose}, ${SEL.composeReadonly}, ${SEL.message}`), 20_000,
      'not_found', 'The conversation did not load.');
  }

  // Ready when the newest messages stop changing. Older history can keep loading above them.
  async function recentReady(limit) {
    let previous = '', stableSince = Date.now();
    const deadline = Date.now() + 8_000;
    while (Date.now() < deadline) {
      const ids = messageElements().map(e => e.getAttribute('msg-id'));
      const tail = ids.slice(-limit).join();
      const loading = document.querySelector(SEL.messagesLoading);
      if (tail !== previous || (loading && ids.length < limit)) { previous = tail; stableSince = Date.now(); }
      if (tail && Date.now() - stableSince > 400) return;
      if (!loading && !tail && document.querySelector(`${SEL.compose}, ${SEL.composeReadonly}`) && Date.now() - stableSince > 800) return;
      await sleep(100);
    }
  }

  async function composeReady() {
    await waitFor(() => document.querySelector(`${SEL.compose}, ${SEL.composeReadonly}`), 10_000,
      'not_found', 'The conversation did not load.');
  }

  const messageElements = () => [...document.querySelectorAll(SEL.message)];

  function readMessage(element) {
    const parts = [...element.querySelectorAll(SEL.messageText)];
    const text = (parts.length ? parts : [...element.querySelectorAll(SEL.messageTextFallback)])
      .map(part => (part.innerText ?? '').trim()).filter(Boolean).join('\n');
    const rcs = element.querySelector('[data-e2e-message-rcs]')?.getAttribute('data-e2e-message-rcs');
    return {
      messageId: element.getAttribute('msg-id'),
      outgoing: element.getAttribute('is-outgoing') === 'true',
      text,
      kind: rcs == null ? null : rcs === 'true' ? 'rcs' : 'sms',
      status: readStatus(element),
      time: textOf(element.querySelector(SEL.messageTime)),
    };
  }

  function readStatus(element) {
    if (element.querySelector('mws-message-status .failed')) return 'failed';
    for (const name of ['read', 'delivered', 'sent', 'sending']) {
      if (element.querySelector(`[data-e2e-${name}-status-icon]`)) return name;
    }
    return null;
  }

  // ---- Sending ----

  const composeText = box => squash('value' in box ? box.value : box.innerText);

  // Google Messages ignores clicks and Enter keys that a script creates. The host delivers real ones.
  let inputSeq = 0;
  const inputWaiters = new Map();

  function hostInput(request) {
    const seq = ++inputSeq;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        inputWaiters.delete(seq);
        reject(new BridgeError('not_sent', 'The browser did not deliver the input. Nothing was sent.'));
      }, 5_000);
      inputWaiters.set(seq, { resolve, reject, timer });
      post({ event: 'pointer', seq, ...request });
    });
  }

  function finishInput(data) {
    const waiter = inputWaiters.get(data.input);
    if (!waiter) return;
    inputWaiters.delete(data.input);
    clearTimeout(waiter.timer);
    if (data.ok) waiter.resolve();
    else waiter.reject(new BridgeError('not_sent', 'The browser did not deliver the input. Nothing was sent.'));
  }

  function selectAll(element) {
    element.focus();
    const range = document.createRange();
    range.selectNodeContents(element);
    const selection = getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
  }

  async function typeInto(element, text) {
    if (element instanceof HTMLInputElement || element instanceof HTMLTextAreaElement) {
      element.focus();
      const prototype = element instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
      Object.getOwnPropertyDescriptor(prototype, 'value').set.call(element, text);
      element.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: text }));
      return;
    }
    selectAll(element);
    if (!text) { document.execCommand('delete', false); return; }
    await hostInput({ action: 'insert', text });
    element.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: text }));
  }

  function visibleSendButton() {
    return [...document.querySelectorAll(SEL.sendButton)].find(button => {
      const rect = button.getBoundingClientRect();
      return !button.disabled && button.getAttribute('aria-disabled') !== 'true' && rect.width > 0 && rect.height > 0;
    });
  }

  async function openNewThread(to, allowContactMatch) {
    await closeThread();
    navigate('/conversations/new');
    const input = await waitFor(() => document.querySelector(SEL.contactInput), 15_000,
      'layout_changed', 'The recipient field did not appear.');
    await typeInto(input, to);
    await sleep(1_500); // contact search
    input.focus();
    await hostInput({ action: 'enter' });
    await waitFor(() => /\/conversations\/(?!new$)[^/]+$/.test(location.pathname) && document.querySelector(SEL.compose),
      20_000, 'not_sent', 'The conversation for this number did not open. Nothing was sent.');
    const label = textOf(document.querySelector(SEL.header));
    const same = digits(label).length >= 7 && digits(label).slice(-7) === digits(to).slice(-7);
    if (!same && !allowContactMatch) {
      throw new BridgeError('recipient_unverified',
        'The opened conversation does not show this number. Nothing was sent.', { recipient: label });
    }
  }

  async function send({ conversationId, to, text, allowContactMatch }) {
    const wanted = squash(text);
    if (!wanted) throw new BridgeError('invalid', 'Text is empty.');
    if (!conversationId === !to) throw new BridgeError('invalid', 'Give either conversationId or to.');
    if (to && !/^\+?[\d\s().-]{7,20}$/.test(to)) throw new BridgeError('invalid', 'The phone number is not valid.');

    if (to) await openNewThread(to, allowContactMatch); else { await openConversation(conversationId); await composeReady(); }
    if (document.querySelector(SEL.composeReadonly)) throw new BridgeError('read_only', 'This conversation does not accept replies.');

    const box = await waitFor(() => document.querySelector(SEL.compose), 10_000, 'not_sent', 'The message box did not appear.');
    if (composeText(box)) throw new BridgeError('draft_present', 'The conversation already has an unsent draft. Nothing was sent.');

    const threadPath = location.pathname;
    const before = new Set(messageElements().map(e => e.getAttribute('msg-id')));
    await typeInto(box, text);
    try {
      await waitFor(() => composeText(box) === wanted, 3_000, 'not_sent', 'The text could not be entered. Nothing was sent.');
      const button = await waitFor(visibleSendButton, 5_000, 'not_sent', 'The Send button is not available. Nothing was sent.');
      if (location.pathname !== threadPath || !box.isConnected) {
        throw new BridgeError('not_sent', 'The conversation changed before sending. Nothing was sent.');
      }
      button.scrollIntoView({ block: 'center', inline: 'center' });
      const rect = button.getBoundingClientRect();
      await hostInput({ action: 'click', x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 });
    } catch (error) {
      if (box.isConnected) await typeInto(box, '');
      throw error;
    }

    // The click was delivered. If the text is still in the box, Google Messages did not take it.
    const takenBy = Date.now() + 2_500;
    while (Date.now() < takenBy && box.isConnected && composeText(box) === wanted && !messageElements().some(e => !before.has(e.getAttribute('msg-id')))) {
      await sleep(100);
    }
    if (box.isConnected && composeText(box) === wanted && !messageElements().some(e => e.getAttribute('is-outgoing') === 'true' && !before.has(e.getAttribute('msg-id')))) {
      await typeInto(box, '');
      throw new BridgeError('not_sent', 'Google Messages did not send the message. Nothing was sent.');
    }

    // From here on the message may have left, so every problem is "unknown", never an error to retry.
    const sentElement = () => {
      const last = messageElements().filter(e => e.getAttribute('is-outgoing') === 'true').at(-1);
      return last && !before.has(last.getAttribute('msg-id')) && squash(readMessage(last).text) === wanted ? last : null;
    };
    let result = { status: 'unknown', messageId: null, kind: null };
    const deadline = Date.now() + 30_000;
    let shownAt = 0;
    while (Date.now() < deadline) {
      let element = null;
      try { element = sentElement(); } catch { /* the page is mid-update */ }
      if (element) {
        shownAt ||= Date.now();
        const { messageId, kind, status } = readMessage(element);
        // "accepted": it is in the thread, but the client shows no delivery status for it.
        const settled = status === 'sending' ? null : status ?? (Date.now() - shownAt > 5_000 ? 'accepted' : null);
        result = { status: settled ?? 'unknown', messageId, kind };
        if (settled) break;
      }
      await sleep(200);
    }
    return { ...result, conversationId: decodeURIComponent(threadPath.split('/').pop()) };
  }

  // ---- Requests ----

  const clampLimit = (value, fallback) => Math.min(Math.max(Number(value) || fallback, 1), 200);

  const methods = {
    async 'conversations.list'({ limit }) {
      return { conversations: readList().slice(0, clampLimit(limit, 25)) };
    },
    async 'messages.list'({ conversationId, limit }) {
      if (!conversationId) throw new BridgeError('invalid', 'conversationId is required.');
      const count = clampLimit(limit, 25);
      await openConversation(conversationId);
      await recentReady(count);
      return { conversationId, messages: messageElements().map(readMessage).slice(-count) };
    },
    send,
  };

  let queue = Promise.resolve();
  host.addEventListener('message', ({ data }) => {
    if (data?.input != null) { finishInput(data); return; }
    if (!data || data.id == null || !Object.hasOwn(methods, data.method)) return;
    queue = queue.then(async () => {
      try {
        if (state !== 'ready') throw new BridgeError('not_ready', `Google Messages is not ready (${state}).`);
        post({ id: data.id, result: await methods[data.method](data.params ?? {}) });
      } catch (error) {
        post({ id: data.id, error: { code: error.code ?? 'internal', message: error.message, ...error.extra } });
      } finally {
        if (/\/conversations\/./.test(location.pathname)) await closeThread().catch(() => {});
      }
    });
  });

  // ---- Start ----

  let scrollTimer;
  document.addEventListener('scroll', () => {
    scrolling = true;
    clearTimeout(scrollTimer);
    scrollTimer = setTimeout(() => { scrolling = false; }, 3_000);
  }, { capture: true, passive: true });
  const tick = () => { updateState(); scanList(); };
  let scheduled = false;
  new MutationObserver(() => {
    if (scheduled) return;
    scheduled = true;
    setTimeout(() => { scheduled = false; tick(); }, 200);
  }).observe(document, { childList: true, subtree: true, characterData: true, attributes: true, attributeFilter: ['data-e2e-is-unread'] });
  setInterval(tick, 1_000);
  updateState();
})();
