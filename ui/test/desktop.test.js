import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

let browser;
before(async () => {
  const executablePath = process.env.CHROME_PATH;
  browser = await chromium.launch({ executablePath, channel: executablePath ? undefined : "chrome" });
});
after(() => browser?.close());

async function desktop(t, options = {}) {
  const page = await browser.newPage();
  t.after(() => page.close());
  page.setDefaultTimeout(5000);
  await page.route("**/*", (route) => {
    const url = new URL(route.request().url());
    if (url.origin !== "https://desktop.invalid") return route.abort();
    const path = url.pathname === "/" ? "/index.html" : url.pathname;
    return route.fulfill({ path: fileURLToPath(new URL("../dist" + path, import.meta.url)) });
  });
  await page.addInitScript((options) => {
    window.sends = [];
    window.helperState = "ready";
    window.__TAURI_INTERNALS__ = {
      async invoke(command, args) {
        switch (command) {
          case "get_snapshot":
            return { helper: { state: window.helperState }, settings: {}, events: [],
              smsStorageWarning: options.warning };
          case "mail_snapshot": return {};
          case "calendar_status": return { connected: false };
          case "list_calendar_reminders": return [];
          case "sign_out_messages": window.helperState = "signed_out"; return;
          case "refresh_status": return { state: window.helperState };
          case "list_conversations":
            return [{ conversationId: "1", name: "Alpha" }, { conversationId: "2", name: "Beta" }];
          case "list_messages":
            if (args.conversationId === "2") {
              if (options.rejectBeta) throw new Error("Beta timeout");
              if (options.delayBeta) await new Promise(resolve => { window.releaseBeta = resolve; });
              return [{ messageId: "b", text: "Beta only" }];
            }
            return [{ messageId: "a", text: "Alpha only" }];
          case "send_reply":
            window.sends.push(args);
            return { status: args.conversationId === "1" ? "unknown" : "sent" };
          default: throw new Error("Unexpected command " + command);
        }
      },
    };
  }, options);
  await page.goto("https://desktop.invalid/");
  const click = name => page.getByRole("button", { name, exact: true }).click();
  const reply = page.getByLabel("Reply", { exact: true });
  return { page, click, reply, sends: () => page.evaluate(() => window.sends) };
}

async function alpha(t, options) {
  const app = await desktop(t, options);
  await app.click("List conversations");
  await app.click("Alpha");
  await app.reply.fill("Alpha draft");
  return app;
}

test("a rejected switch removes the previous conversation and disables sending", async t => {
  const { page, click, reply, sends } = await alpha(t, { rejectBeta: true });
  await click("Beta");
  await page.getByText("Error: Beta timeout").waitFor();
  assert.equal(await page.getByText("Alpha only").count(), 0);
  assert.equal(await reply.inputValue(), "");
  assert.ok(await reply.isDisabled());
  assert.ok(await page.getByRole("button", { name: "Send reply" }).isDisabled());
  assert.deepEqual(await sends(), []);
});

test("an unconfirmed draft and warning never follow a successful switch", async t => {
  const { page, click, reply, sends } = await alpha(t);
  await click("Send reply");
  await page.getByText(/Not confirmed/).waitFor();
  await click("Beta");
  await page.getByText("Beta only").waitFor();
  assert.equal(await reply.inputValue(), "");
  assert.equal(await page.getByText(/Not confirmed/).count(), 0);
  await page.getByRole("heading", { name: "Conversation with Beta" }).waitFor();
  await reply.fill("Beta reply");
  await click("Send reply");
  await page.getByText("Send status: sent.").waitFor();
  assert.deepEqual(await sends(), [
    { conversationId: "1", text: "Alpha draft" },
    { conversationId: "2", text: "Beta reply" },
  ]);
});

test("sign-out clears a draft even when the next session reuses a conversation ID", async t => {
  const { page, click, reply } = await alpha(t);
  await click("Sign out");
  await page.getByText("Signed out", { exact: true }).waitFor();
  await page.evaluate(() => { window.helperState = "ready"; });
  await click("Refresh status");
  await click("List conversations");
  await click("Alpha");
  await page.getByText("Alpha only").waitFor();
  assert.equal(await reply.inputValue(), "");
});

test("a delayed read cannot restore a conversation after session loss", async t => {
  const { page, click, reply } = await alpha(t, { delayBeta: true });
  await click("Beta");
  await page.waitForFunction(() => !!window.releaseBeta);
  assert.ok(await reply.isDisabled());
  await page.evaluate(() => { window.helperState = "signed_out"; });
  await page.getByText("Signed out", { exact: true }).waitFor();
  await page.evaluate(() => window.releaseBeta());
  await page.locator("button:enabled", { hasText: "Refresh status" }).waitFor();
  assert.equal(await page.getByText("Beta only").count(), 0);
  assert.equal(await reply.inputValue(), "");
});

test("incoming storage failures are visible in the desktop", async t => {
  const warning = "Incoming messages not saved this session: 1. Check Google Messages.";
  const { page } = await desktop(t, { warning });
  assert.equal(await page.getByRole("alert").innerText(), warning);
});
