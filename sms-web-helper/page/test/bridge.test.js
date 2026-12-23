import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { chromium } from 'playwright-core';

const file = name => readFileSync(new URL(name, import.meta.url), 'utf8');
const bridge = file('../bridge.js'), fixture = file('./fixture.html');
// Stands in for the WebView2 host object.
const hostStub = `(() => {
  const listeners = [];
  window.fromPage = [];
  (window.chrome ??= {}).webview = {
    postMessage: m => window.fromPage.push(structuredClone(m)),
    addEventListener: (_, f) => listeners.push(f),
  };
  window.toPage = data => listeners.forEach(f => f({ data }));
})();`;

let browser;
before(async () => { browser = await chromium.launch({ executablePath: process.env.CHROME_PATH, channel: process.env.CHROME_PATH ? undefined : 'chrome' }); });
after(() => browser.close());

async function open(t, setup = '') {
  const context = await browser.newContext({ viewport: { width: 1200, height: 800 } });
  t.after(() => context.close());
  await context.route('https://messages.google.com/**', r => r.fulfill({ contentType: 'text/html', body: fixture }));
  const page = await context.newPage();
  await page.addInitScript(hostStub + bridge);
  await page.goto('https://messages.google.com/web/u/0/conversations');
  if (setup) await page.evaluate(setup);
  let nextId = 0;
  const events = name => page.evaluate(n => fromPage.filter(m => m.event === n), name);
  const call = async (method, params = {}, timeout = 60_000) => {
    const id = ++nextId;
    await page.evaluate(m => toPage(m), { id, method, params });
    return (await page.waitForFunction(i => fromPage.find(m => m.id === i), id, { timeout })).jsonValue();
  };
  const state = name => page.waitForFunction(n => fromPage.filter(m => m.event === 'state').at(-1)?.state === n, name, { timeout: 60_000 });
  // The real helper turns these requests into trusted browser input. Playwright's mouse and keyboard do the same.
  let servicing = true;
  t.after(() => { servicing = false; });
  (async () => {
    const done = new Set();
    while (servicing) {
      const pending = await page.evaluate(() => fromPage.filter(m => m.event === 'pointer')).catch(() => []);
      for (const request of pending) {
        if (done.has(request.seq)) continue;
        done.add(request.seq);
        try {
          if (request.action === 'click') await page.mouse.click(request.x, request.y);
          else if (request.action === 'insert') await page.keyboard.insertText(request.text);
          else if (request.action === 'enter') await page.keyboard.press('Enter');
          await page.evaluate(seq => toPage({ input: seq, ok: true }), request.seq);
        } catch {
          await page.evaluate(seq => toPage({ input: seq, ok: false }), request.seq).catch(() => {});
        }
      }
      await new Promise(resolve => setTimeout(resolve, 20));
    }
  })();
  return { page, call, events, state };
}

test('reports ready, then lists conversations', async t => {
  const { call, state } = await open(t); await state('ready');
  const { result } = await call('conversations.list');
  assert.deepEqual(result.conversations.map(c => [c.conversationId, c.name, c.unread]), [['42', 'Alex', false], ['43', 'Bank', false]]);
});

test('a notified message is reported once, with the full text', async t => {
  const { page, events, state } = await open(t); await state('ready');
  await page.waitForTimeout(1200);
  await page.evaluate(() => receive(42, 'Your code is\n123456', { title: 'Alex \u2022 2 new' }));
  await page.waitForTimeout(4000);
  const got = await events('message');
  assert.equal(got.length, 1);
  assert.deepEqual([got[0].conversationId, got[0].from, got[0].text, got[0].source], ['42', 'Alex', 'Your code is\n123456', 'notification']);
});

test('identical messages sent twice are both reported', async t => {
  const { page, events, state } = await open(t); await state('ready');
  await page.waitForTimeout(1200);
  await page.evaluate(() => { receive(42, 'ok'); receive(42, 'ok'); });
  await page.waitForTimeout(4000);
  assert.equal((await events('message')).length, 2);
});

test('service worker notifications are captured', async t => {
  const { page, events, state } = await open(t); await state('ready');
  await page.evaluate(() => ServiceWorkerRegistration.prototype.showNotification('Alex', { body: 'hi', tag: 'cid:42', actions: [{ action: 'reply' }] }));
  assert.equal((await events('message'))[0].text, 'hi');
});

test('a message without a notification is picked up from the list', async t => {
  const { page, events, state } = await open(t); await state('ready');
  await page.waitForTimeout(1200);
  await page.evaluate(() => receive(42, 'quiet one', { notify: false }));
  await page.waitForTimeout(4500);
  assert.deepEqual((await events('message')).map(m => [m.text, m.source]), [['quiet one', 'list']]);
});

test('unread messages already present at start are not reported as new', async t => {
  const { page, events, state } = await open(t, `db[42].unread = true; render();`); await state('ready');
  await page.waitForTimeout(4500);
  assert.equal((await events('message')).length, 0);
});

test('a read returns the newest messages without waiting for older history', async t => {
  const { page, call, state } = await open(t, `
    db[42].messages = [{ id: 'old', text: 'older' }, { id: 'm1', text: 'See you soon' }, { id: 'm2', text: 'Thanks!', out: true, status: 'delivered' }];
    const renderThread = render;
    window.render = () => {
      renderThread();
      const list = document.querySelector('[data-e2e-messages-list]');
      if (!list || window.historyReady) return;
      list.querySelector('[msg-id=old]')?.remove();
      if (!window.historyTimer) window.historyTimer = setTimeout(() => { window.historyReady = true; render(); }, 4000);
    };
    render();
  `);
  await state('ready');
  const started = Date.now();
  const { result } = await call('messages.list', { conversationId: '42', limit: 2 });
  assert.deepEqual(result.messages.map(m => m.messageId), ['m1', 'm2']);
  assert.ok(Date.now() - started < 2500, 'read waited for older history');
  assert.equal(await page.evaluate(() => window.historyReady === true), false);
});

test('reads a thread and leaves it afterwards', async t => {
  const { page, call, state } = await open(t); await state('ready');
  const { result } = await call('messages.list', { conversationId: '42' });
  assert.deepEqual(result.messages.map(m => [m.messageId, m.outgoing, m.text, m.status]), [['m1', false, 'See you soon', null], ['m2', true, 'Thanks!', 'delivered']]);
  await page.waitForFunction(() => location.pathname.endsWith('/conversations'));
});

test('sends once and confirms', async t => {
  const { page, call, state } = await open(t); await state('ready');
  const { result } = await call('send', { conversationId: '42', text: 'On my way\nsee you' });
  assert.deepEqual([result.status, result.kind, result.conversationId], ['sent', 'rcs', '42']);
  assert.equal((await page.evaluate(() => sends)).length, 1);
});

test('back-to-back sends go to the right conversations, in order', async t => {
  const { page, call, state } = await open(t, `db[44] = { name: 'Sam', snippet: 'yo', messages: [{ id: 's1', text: 'yo' }] }; render();`); await state('ready');
  await Promise.all([call('send', { conversationId: '42', text: 'one' }), call('send', { conversationId: '44', text: 'two' })]);
  assert.deepEqual(await page.evaluate(() => sends), [{ id: '42', text: 'one' }, { id: '44', text: 'two' }]);
});

test('a failed delivery is reported as failed', async t => {
  const { call, state } = await open(t, `mode.status = 'failed';`); await state('ready');
  assert.equal((await call('send', { conversationId: '42', text: 'x' })).result.status, 'failed');
});

test('an unconfirmed send is unknown and is not retried, even when an older message has the same text', async t => {
  const { page, call, state } = await open(t, `mode.swallow = true;`); await state('ready');
  assert.equal((await call('send', { conversationId: '42', text: 'Thanks!' })).result.status, 'unknown');
  assert.equal((await page.evaluate(() => sends)).length, 1);
});

test('refuses to send over a draft, to a read-only thread, or with bad input', async t => {
  const { page, call, state } = await open(t, `db[42].draft = 'half written'; render();`); await state('ready');
  assert.equal((await call('send', { conversationId: '42', text: 'x' })).error.code, 'draft_present');
  assert.equal((await call('send', { conversationId: '43', text: 'x' })).error.code, 'read_only');
  assert.equal((await call('send', { conversationId: '42', text: '  ' })).error.code, 'invalid');
  assert.equal((await call('send', { conversationId: '42', to: '+12125550100', text: 'x' })).error.code, 'invalid');
  assert.equal((await page.evaluate(() => sends)).length, 0);
});

test('sends to a new number, but not when a different recipient opens', async t => {
  const ok = await open(t); await ok.state('ready');
  assert.equal((await ok.call('send', { to: '+1 (212) 555-0100', text: 'hello' })).result.status, 'sent');
  const wrong = await open(t, `newHeader = 'Mom';`); await wrong.state('ready');
  const { error } = await wrong.call('send', { to: '+12125550100', text: 'hello' });
  assert.deepEqual([error.code, error.recipient], ['recipient_unverified', 'Mom']);
  assert.equal((await wrong.page.evaluate(() => sends)).length, 0);
});

test('reports every connection state, and refuses requests unless ready', async t => {
  const { page, call, state } = await open(t); await state('ready');
  const show = js => page.evaluate(js + '; render();');
  await show(`view = 'welcome'`); await state('signed_out');
  assert.equal((await call('conversations.list')).error.code, 'not_ready');
  await show(`view = 'offline'`); await state('phone_offline');
  await show(`view = 'app'; dialogText = 'Google Messages for web is temporarily paused from inactivity. To stay connected to the web, continue.'`); await state('paused');
  await show(`dialogText = 'Google Messages for web is open in more than one tab or browser'`); await state('in_use_elsewhere');
  await show(`dialogText = ''`); await state('ready');
  await show(`view = 'broken'`); await state('layout_changed');
});
