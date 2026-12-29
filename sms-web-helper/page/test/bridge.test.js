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

async function open(t, setup = '', { dropClickAck = false, beforeClick } = {}) {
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
          if (request.action === 'click') {
            if (beforeClick) await page.evaluate(beforeClick);
            await page.mouse.click(request.x, request.y);
            if (dropClickAck) continue;
          }
          else if (request.action === 'insert') await page.keyboard.insertText(request.text);
          else if (request.action === 'enter') await page.keyboard.press('Enter');
          await page.evaluate(seq => {
            toPage({ input: seq, ok: true });
            window.acknowledged = seq;
          }, request.seq);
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

test('account changes between list, read and send reject the previous account path', async t => {
  const { page, call, state, events } = await open(t); await state('ready');
  const { result } = await call('conversations.list');
  const { accountPath, conversationId } = result.conversations[0];
  assert.equal(accountPath, '/web/u/0');
  const params = { accountPath, conversationId };
  assert.equal((await call('messages.list', params)).result.conversationId, '42');
  await page.evaluate(() => {
    history.pushState(null, '', '/web/u/1/conversations');
    render();
  });
  assert.equal((await call('messages.list', params)).error?.code, 'interrupted');
  assert.equal((await call('send', { ...params, text: 'private' })).error?.code, 'interrupted');
  await page.evaluate(() => {
    toPage({ id: 99, method: 'send', params: { conversationId: '42', text: 'queued' } });
    history.pushState(null, '', '/web/u/0/conversations');
    render();
  });
  await page.waitForFunction(() => fromPage.some(m => m.id === 99));
  assert.equal(await page.evaluate(() => fromPage.find(m => m.id === 99).error?.code), 'interrupted');
  assert.deepEqual(await events('pointer'), []);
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

test('a lost click acknowledgement leaves a single uncertain send', async t => {
  const { page, call, state } = await open(t, '', { dropClickAck: true });
  await state('ready');
  const reply = await call('send', { conversationId: '42', text: 'only once' });
  assert.equal(reply.result?.status, 'unknown');
  assert.deepEqual(await page.evaluate(() => sends), [{ id: '42', text: 'only once' }]);
  await page.locator('a[href$="/43"]').click();
  assert.ok(page.url().endsWith('/43'), 'lost acknowledgement must not disable manual navigation');
});

test('a host click arriving after timeout cannot send a replacement draft', async t => {
  const { page, call, state } = await open(t, '', { beforeClick: async () => {
    await new Promise(resolve => setTimeout(resolve, 5300));
    delete db[43];
    db[44] = { ...db[42], name: 'Sam', draft: 'my draft' };
    history.pushState(null, '', '/web/u/0/conversations/44');
    render();
    document.querySelector('.real').disabled = false;
  } });
  await state('ready');
  const reply = await call('send', { conversationId: '42', text: 'hello' });
  assert.equal(reply.result?.status, 'unknown');
  await page.waitForFunction(() => window.acknowledged === 2);
  assert.deepEqual(await page.evaluate(() => sends), []);
  assert.equal(await page.locator('[data-e2e-message-input-box]').innerText(), 'my draft');
});

test('a slow draft clear after dispatch never reports a clean refusal', async t => {
  const { page, call, state } = await open(t, 'mode.delay = 3200');
  await state('ready');
  const reply = await call('send', { conversationId: '42', text: 'slow' });
  assert.ok(['unknown', 'sent'].includes(reply.result?.status));
  assert.deepEqual(await page.evaluate(() => sends), [{ id: '42', text: 'slow' }]);
});

test('a switch while the host delivers a click leaves the other draft untouched', async t => {
  const { page, call, state } = await open(t, '', { beforeClick: () => {
    delete db[43];
    db[44] = { ...db[42], name: 'Sam', draft: 'my draft' };
    history.pushState(null, '', '/web/u/0/conversations/44');
    render();
    document.querySelector('.real').disabled = false;
  } });
  await state('ready');
  const reply = await call('send', { conversationId: '42', text: 'hello' });
  assert.equal(reply.result?.status, 'unknown');
  assert.deepEqual(await page.evaluate(() => sends), []);
  assert.equal(await page.locator('[data-e2e-message-input-box]').innerText(), 'my draft');
});

test('a switch while the requested thread loads never types into its replacement', async t => {
  const { page, call, state, events } = await open(t, `
    db[44] = { name: 'Sam', snippet: '', messages: [] };
    delete db[42];
    render();
    addEventListener('popstate', () => {
      if (location.pathname.endsWith('/42')) setTimeout(() => {
        history.pushState(null, '', '/web/u/0/conversations/44');
        render();
      }, 150);
    });
  `);
  await state('ready');
  const reply = await call('send', { conversationId: '42', text: 'private' });
  assert.equal(reply.error?.code, 'interrupted');
  assert.deepEqual(await events('pointer'), []);
  assert.deepEqual(await page.evaluate(() => sends), []);
});

test('a switch during read stabilization cannot expose a different account or thread', async t => {
  for (const path of ['/web/u/0/conversations/43', '/web/u/1/conversations/42']) {
    const { call, state } = await open(t, `
      document.addEventListener('click', () => setTimeout(() => {
        history.pushState(null, '', '${path}');
        render();
      }, 150), { once: true });
    `);
    await state('ready');
    const reply = await call('messages.list', { conversationId: '42' });
    assert.equal(reply.error?.code, 'interrupted');
    assert.equal(reply.result, undefined);
  }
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

test('a matching suffix or an empty header cannot authorize a send', async t => {
  const { page, call, state } = await open(t);
  await state('ready');
  for (const header of ['+1 646 555 0100', '']) {
    await page.evaluate(value => window.newHeader = value, header);
    const reply = await call('send', { to: '+12125550100', text: 'hello' });
    assert.equal(reply.error?.code, 'recipient_unverified');
    assert.equal(reply.error.confirmation, undefined);
  }
  assert.deepEqual(await page.evaluate(() => sends), []);
});

test('saved contact confirmation requires the same label and account-specific thread', async t => {
  const { page, call, state } = await open(t, "newHeader = 'Mom'");
  await state('ready');
  const params = { to: '+12125550100', text: 'hello' };
  assert.equal((await call('send', { ...params, allowContactMatch: true })).error?.code, 'invalid');
  const { error } = await call('send', params);
  assert.deepEqual(error?.confirmation, { recipient: 'Mom', threadPath: '/web/u/0/conversations/77' });
  const confirmed = { ...params, confirmation: error.confirmation };
  await page.evaluate(() => window.newHeader = 'Dad');
  assert.equal((await call('send', confirmed)).error?.code, 'recipient_unverified');
  await page.evaluate(() => { window.newHeader = 'Mom'; window.newId = '78'; });
  assert.equal((await call('send', confirmed)).error?.code, 'recipient_unverified');
  assert.deepEqual(await page.evaluate(() => sends), []);
  await page.evaluate(() => window.newId = '77');
  assert.equal((await call('send', confirmed)).result?.status, 'sent');
  assert.deepEqual(await page.evaluate(() => sends), [{ id: '77', text: 'hello' }]);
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

test('negotiated document rejects a stale context even when the same slot returns', async t => {
  const { page, call, state, events } = await open(t);
  await state('ready');
  await page.evaluate(() => toPage({ activate: 'document' }));
  const original = (await events('state')).at(-1);
  assert.equal(original.epoch, 'document');
  const params = { context: original.context, epoch: original.epoch, accountPath: original.accountPath, limit: 10 };
  assert.ok((await call('conversations.list', params)).result);
  for (const slot of [1, 0]) {
    await page.evaluate(i => { history.pushState(null, '', '/web/u/' + i + '/conversations'); render(); }, slot);
    await page.waitForFunction(i => fromPage.filter(m => m.event === 'state').at(-1).accountPath === '/web/u/' + i, slot);
  }
  assert.equal((await call('messages.list', { ...params, conversationId: '42' })).error.code, 'interrupted');
});
