import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { readFileSync } from "node:fs";
import { chromium } from "playwright-core";

const schema = JSON.parse(readFileSync(new URL("../../crates/desksignal-core/settings.schema.json", import.meta.url), "utf8"));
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
    window.patches = [];
    const settings = Object.fromEntries(options.schema.groups.flatMap(g => g.settings.map(f => [f.id, f.default])));
    window.exports = [];
    window.creates = [];
    window.retries = [];
    window.googleRequests = [];
    window.actions = [];
    window.copies = [];
    Object.defineProperty(navigator, "clipboard", { value: { async writeText(value) {
      if (options.copyFailed) {
        options.copyFailed = false;
        throw new Error("Clipboard unavailable");
      }
      window.copies.push(value);
    } } });
    let gmail = options.gmail ?? {};
    let calendar = !!options.calendar;
    window.helperState = "ready";
    window.accountPath = "/web/u/0";
    window.riskAcknowledged = options.riskAcknowledged !== false;
    const filterStatus = () => ({
      backend: "cloud", queued: 0, hasTypesafeKey: !!window.typeSafeKey,
      detail: window.typeSafeKey ? null : "Save a TypeSafe API key to use Jev when no rule matches.",
    });
    window.__TAURI_INTERNALS__ = {
      transformCallback() { return 1; },
      async invoke(command, args) {
        switch (command) {
          case "open_assistant":
          case "mail_refresh":
          case "mail_one_click_rule":
          case "mail_delete_rule":
          case "sms_one_click_rule":
          case "sms_delete_rule":
            window.actions.push([command, args]);
            return;
          case "export_settings": window.exports.push(args.includeSecrets); return;
          case "import_settings": return options.importReport ?? null;
          case "reset_settings": return { settings: { notificationsEnabled: true, theme: "system" }, warnings: [] };
          case "plugin:event|listen": return 1;
          case "assistant_snapshot": return { messages: [], pending: [], status: {} };
          case "save_app_settings": window.patches.push(args.changes); return Object.assign(settings, args.changes);
          case "get_theme": return settings.theme;
          case "get_snapshot":
            return { messagesRiskAcknowledged: window.riskAcknowledged, pluginsRevision: 1, settings, schema: options.schema, plugins: options.absent ? [] : [{
              name: "Google Messages", id: "google.messages", phase: "connected", state: window.helperState,
              connectionHandle: window.helperState === "ready" ? window.accountPath : null, controlHandle: "control",
              features: window.helperState === "ready" ? ["threads.read", ...(options.readOnly ? [] : ["threads.reply","inbox.receive"]), "connection.ui"] : ["connection.ui"],
              issue: options.warning, chat: false, filtering: false
            }] };
          case "plugin_data": return { events: options.incoming ?? [], rules: options.smsRules ?? [] };
          case "google_configured":
            if (options.configError) {
              options.configError = false;
              throw new Error("Unavailable");
            }
            return !!options.pilot;
          case "google_has_client_secret":
            if (options.readError) {
              options.readError = false;
              throw new Error("Could not read the secret");
            }
            return options.savedSecret ?? true;
          case "google_save_client_secret":
            if (options.vaultError) throw new Error("Could not save the secret");
            window.savedSecret = args.secret;
            return;
          case "google_clear_client_secret": window.savedSecret = null; return;
          case "connect_google": {
            window.googleArgs = args;
            window.googleRequests.push(args);
            const grant = options.grants?.shift() ?? args;
            if (grant.denied) throw new Error("Google sign-in cancelled");
            if (grant.gmail) gmail = { connected: true, hasSavedCredentials: true, email: "user@example.org" };
            if (grant.events) calendar = true;
            return grant.gmail ? (grant.events ? "Gmail and Calendar" : "Gmail only") : "Calendar only";
          }
          case "acknowledge_messages_risk":
            if (options.failAcknowledgment) throw new Error("Could not save acknowledgment");
            window.riskAcknowledged = true;
            return;
          case "mail_snapshot": return { messages: [], rules: [], ...(window.mailbox ?? gmail) };
          case "mail_disconnect": gmail = {}; return;
          case "sms_list_rules": return [];
          case "filter_status":
            if (options.filterError) {
              options.filterError = false;
              throw new Error("state not managed for field `state` on command `filter_status`");
            }
            return filterStatus();
          case "filter_save_typesafe_key":
            if (options.filterSaveError) throw new Error("Internal storage error");
            window.typeSafeKey = args.key;
            return filterStatus();
          case "filter_clear_typesafe_key": window.typeSafeKey = null; return filterStatus();
          case "open_typesafe_console": window.consoleOpened = true; return;
          case "calendar_status":
            if (options.calendarError || window.calendarUnavailable) {
              options.calendarError = false;
              throw new Error("Calendar unavailable");
            }
            return { connected: calendar, hasClient: true };
          case "disconnect_google_calendar": calendar = false; return;
          case "connect_google_calendar": throw new Error("No fresh refresh token");
          case "list_calendar_events":
            if (options.delayEvents) await new Promise(resolve => { window.releaseEvents = resolve; });
            return options.events ?? [];
          case "list_calendar_reminders": return options.reminders ?? [];
          case "create_calendar_event":
            window.creates.push(args);
            if (options.calendar === "uncertain") {
              throw new Error("Event creation is unconfirmed. Check Google Calendar before trying again.");
            }
            return { event: { ...args, id: "confirmed" }, reminderScheduled: false };
          case "retry_calendar_reminder":
            window.retries.push(args);
            return;
          case "plugin_control": window.helperState = "signed_out"; return;
          case "refresh_status": return { state: window.helperState };
          case "list_conversations":
            return (window.listedNames ?? ["Alpha", "Beta"]).map((name, i) => ({
              conversationId: String(i + 1), name, accountPath: window.accountPath,
              snippet: "Conversation preview", unread: false, muted: false, time: "12:00",
            }));
          case "list_messages":
            if (args.handle !== window.accountPath) throw new Error("Account changed");
            if (args.conversationId === "2") {
              if (options.rejectBeta) throw new Error("Beta timeout");
              if (options.delayBeta) await new Promise(resolve => { window.releaseBeta = resolve; });
              return {selection:"b", messages:[{ messageId: "b", text: "Beta only" }]};
            }
            return {selection:"a", messages:[{ messageId: "a", text: "Alpha only" }]};
          case "send_reply":
            window.sends.push(args);
            if (options.delaySend) await new Promise(resolve => { window.releaseSend = resolve; });
            return { status: options.sendStatus ?? (args.conversationId === "1" ? "unknown" : "sent") };
          default: throw new Error("Unexpected command " + command);
        }
      },
    };
  }, { schema, ...options });
  await page.goto("https://desktop.invalid/" + (options.assistant ? "?view=assistant" : ""));
  const click = name => page.getByRole("button", { name, exact: true }).click();
  if (!options.assistant && !options.workspace) await click(options.view ?? "Connections");
  if (options.preview) {
    await click("Preview workspace");
    await page.getByRole("dialog").waitFor();
  }
  page.on("dialog", dialog => {
    if (dialog.message().startsWith("Opening a conversation")) return dialog.accept();
    return dialog.dismiss();
  });
  const reply = page.getByLabel(/^Reply to /);
  return { page, click, reply, sends: () => page.evaluate(() => window.sends) };
}

test("both desktop windows defer startup until the host registers AppState", () => {
  const config = JSON.parse(readFileSync(new URL("../../src-tauri/tauri.conf.json", import.meta.url), "utf8"));
  for (const label of ["main", "assistant"]) {
    assert.equal(config.app.windows.find(w => w.label === label)?.create, false, label);
  }
});

test("Jev status recovers after a startup failure without exposing Tauri errors", async t => {
  const { page } = await desktop(t, { view: "Rules & filtering", filterError: true });
  const retry = page.getByText(/Could not check Jev status/);
  await retry.waitFor();
  assert.equal(await page.getByText(/state not managed/).count(), 0);
  await page.getByText(/Save a TypeSafe API key/).waitFor();
  assert.equal(await retry.count(), 0);
});

test("Jev uses a separate TypeSafe key and shows the direct destination for texts", async t => {
  const { page, click } = await desktop(t);
  await page.getByLabel(/Filter new texts with TypeSafe Jev .*jev-latest .*api\.typesafe\.ai\/v1\/systemone/).waitFor();
  await click("Rules & filtering");
  await click("Get a key from TypeSafe");
  assert.ok(await page.evaluate(() => window.consoleOpened));
  const input = page.getByLabel("TypeSafe API key", { exact: true });
  assert.equal(await input.getAttribute("type"), "password");
  await input.fill("   ");
  assert.ok(await page.getByRole("button", { name: "Save TypeSafe key" }).isDisabled());
  await input.fill("  test-key  ");
  await click("Save TypeSafe key");
  await page.getByText("TypeSafe API key saved.").waitFor();
  assert.equal(await input.inputValue(), "");
  assert.equal(await page.evaluate(() => window.typeSafeKey), "test-key");
  await click("Remove TypeSafe key");
  await page.getByText(/Save a TypeSafe API key/).waitFor();
  assert.equal(await page.evaluate(() => window.typeSafeKey), null);
  assert.ok(await page.getByRole("button", { name: "Remove TypeSafe key" }).isDisabled());
});

test("Jev status refreshes keep a key save failure visible", async t => {
  const { page, click } = await desktop(t, { view: "Rules & filtering", filterSaveError: true, filterError: true });
  await page.getByText(/Could not check Jev status/).waitFor();
  const input = page.getByLabel("TypeSafe API key", { exact: true });
  await input.fill("test-key");
  await click("Save TypeSafe key");
  await page.getByText(/Save a TypeSafe API key/).waitFor();
  assert.ok(await page.getByText("Could not save the TypeSafe API key.").isVisible());
  assert.equal(await input.inputValue(), "");
});

test("pilot sends only selected services and defaults to local mail", async t => {
  const { page, click } = await desktop(t, { pilot: true });
  await page.getByLabel(/Calendar · See upcoming/).uncheck();
  await click("Continue with Google");
  await page.getByText("Gmail only").waitFor();
  assert.deepEqual(await page.evaluate(() => window.googleArgs), { gmail: true, events: false, cloudMail: false });
  assert.equal(await page.getByText("OAuth client ID").first().isVisible(), false);
});

test("Google secret is masked, saved separately, replaceable and removable", async t => {
  const { page, click } = await desktop(t, { pilot: true, savedSecret: false });
  const input = page.getByLabel("Google client secret", { exact: true });
  const connect = page.getByRole("button", { name: "Continue with Google" });
  assert.equal(await input.getAttribute("type"), "password");
  assert.ok(await connect.isDisabled());
  await input.fill("  ");
  assert.ok(await page.getByRole("button", { name: "Save secret" }).isDisabled());
  await input.fill(" desktop-test ");
  await click("Save secret");
  await page.getByText("Google client secret saved on this PC.").waitFor();
  assert.equal(await page.evaluate(() => window.savedSecret), "desktop-test");
  assert.ok(await connect.isEnabled());
  await click("Manage secret");
  assert.equal(await input.inputValue(), "");
  await input.fill("replacement");
  await click("Replace secret");
  await click("Continue with Google");
  await page.getByText("Gmail and Calendar", { exact: true }).waitFor();
  assert.deepEqual(await page.evaluate(() => [window.savedSecret, window.patches, window.googleArgs]),
    ["replacement", [], { gmail: true, events: true, cloudMail: false }]);
  await click("Manage secret");
  await click("Remove secret");
  await page.getByRole("button", { name: "Save secret" }).waitFor();
  assert.equal(await page.evaluate(() => window.savedSecret), null);
  await click("Disconnect Gmail");
  assert.ok(await page.getByRole("button", { name: "Connect Gmail", exact: true }).isDisabled());
});

test("Calendar already connected lets Gmail use the saved secret without manual credentials", async t => {
  const { page, click } = await desktop(t, { pilot: true, absent: true, calendar: "connected" });
  await page.getByText("Calendar · Connected", { exact: true }).waitFor();
  assert.equal(await page.getByLabel(/OAuth client|App password|Gmail address|Google client secret/).count(), 0);
  assert.equal(await page.getByLabel(/Allow AI filtering and chat/).isChecked(), false);
  await click("Connect Gmail");
  await page.getByText("Connected as user@example.org").waitFor();
  await page.getByText("Gmail · Connected", { exact: true }).waitFor();
  assert.deepEqual(await page.evaluate(() => window.googleRequests),
    [{ gmail: true, events: false, cloudMail: false }]);
  assert.ok(await page.getByText("Calendar · Connected", { exact: true }).isVisible());
  assert.equal(await page.getByRole("button", { name: "Connect Gmail", exact: true }).count(), 0);
});

test("Calendar first then Gmail honors explicit mail sharing and keeps Calendar", async t => {
  const { page, click } = await desktop(t, { pilot: true });
  await page.getByLabel(/Gmail · Read inbox/).uncheck();
  await click("Continue with Google");
  await page.getByLabel(/Allow AI filtering and chat/).check();
  await click("Connect Gmail");
  await page.getByText("Connected as user@example.org").waitFor();
  await click("Disconnect Gmail");
  await page.getByRole("button", { name: "Connect Gmail", exact: true }).waitFor();
  await page.getByText("Gmail only", { exact: true }).waitFor({ state: "detached" });
  assert.equal(await page.getByLabel(/Allow AI filtering and chat/).isChecked(), false);
  assert.deepEqual(await page.evaluate(() => window.googleRequests), [
    { gmail: false, events: true, cloudMail: false },
    { gmail: true, events: false, cloudMail: true },
  ]);
});

test("Gmail first then Calendar keeps the existing mailbox and requests Calendar alone", async t => {
  const { page, click } = await desktop(t, { pilot: true });
  await page.getByLabel(/Calendar · See upcoming/).uncheck();
  await click("Continue with Google");
  await click("Connect Calendar");
  await page.getByText("Calendar · Connected", { exact: true }).waitFor();
  assert.ok(await page.getByText("Connected as user@example.org").isVisible());
  assert.deepEqual(await page.evaluate(() => window.googleRequests), [
    { gmail: true, events: false, cloudMail: false },
    { gmail: false, events: true, cloudMail: false },
  ]);
});

test("partial consent and denial offer only the missing service for retry", async t => {
  const { page, click } = await desktop(t, { pilot: true, grants: [{ events: true }, { denied: true }] });
  await click("Continue with Google");
  await page.getByText("Calendar only", { exact: true }).waitFor();
  await click("Connect Gmail");
  await page.getByText(/Google sign-in cancelled/).waitFor();
  await click("Connect Gmail");
  await page.getByText("Connected as user@example.org").waitFor();
  assert.deepEqual(await page.evaluate(() => window.googleRequests), [
    { gmail: true, events: true, cloudMail: false },
    { gmail: true, events: false, cloudMail: false },
    { gmail: true, events: false, cloudMail: false },
  ]);
});

test("manual credentials require opting into advanced setup on pilot builds", async t => {
  const { page, click } = await desktop(t, { pilot: true, configError: true });
  await page.getByText("Could not check Google setup.").waitFor();
  assert.equal(await page.getByLabel(/OAuth client|App password fallback/).count(), 0);
  await click("Retry Google setup");
  await click("Advanced Google setup");
  await page.getByText(/Advanced Gmail setup/).click();
  await page.getByLabel("App password fallback").fill("test-only");
  assert.ok(await page.getByLabel("OAuth client ID", { exact: true }).last().isVisible());
  await click("Back to Connect Google");
  await page.getByRole("button", { name: "Continue with Google" }).waitFor();
  assert.equal(await page.getByLabel(/OAuth client|App password fallback/).count(), 0);
  await click("Advanced Google setup");
  await page.getByText(/Advanced Gmail setup/).click();
  assert.equal(await page.getByLabel("App password fallback").inputValue(), "");
});

test("builds without a shared client retain advanced Gmail and Calendar setup", async t => {
  const { page } = await desktop(t, { pilot: false, absent: true });
  await page.getByText(/Advanced Gmail setup/).click();
  assert.ok(await page.getByLabel("App password fallback").isVisible());
  assert.equal(await page.getByLabel("OAuth client ID", { exact: true }).count(), 2);
  assert.equal(await page.getByRole("heading", { name: "Connect Google" }).count(), 0);
});

test("saved Gmail awaiting sync stays separate from the Google client secret", async t => {
  const { page, click } = await desktop(t, { pilot: true, gmail: { hasSavedCredentials: true }, calendarError: true });
  await page.getByText(/Gmail · Sign-in saved/).waitFor();
  await click("Retry Calendar status");
  await page.getByRole("button", { name: "Connect Calendar", exact: true }).waitFor();
  assert.ok(await page.getByRole("button", { name: "Retry saved sign-in" }).isVisible());
  assert.equal(await page.getByRole("button", { name: "Connect Gmail", exact: true }).count(), 0);
});

test("failed Google secret save clears the field and keeps sign-in disabled", async t => {
  const { page, click } = await desktop(t, { pilot: true, savedSecret: false, vaultError: true });
  const input = page.getByLabel("Google client secret", { exact: true });
  await input.fill("desktop-test");
  await click("Save secret");
  await page.getByText(/Could not save the secret/).waitFor();
  assert.equal(await input.inputValue(), "");
  assert.ok(await page.getByRole("button", { name: "Continue with Google" }).isDisabled());
});

test("a vault read error offers retry before editing a saved Google secret", async t => {
  const { page, click } = await desktop(t, { pilot: true, readError: true });
  await page.getByText(/Could not read the secret/).waitFor();
  assert.equal(await page.getByLabel("Google client secret", { exact: true }).count(), 0);
  await click("Retry secret check");
  await page.getByText("Google client secret saved on this PC.").waitFor();
});

test("disconnecting Calendar preserves recovery from a failed secret check", async t => {
  const { page, click } = await desktop(t, { pilot: true, calendar: "connected", readError: true });
  await page.getByText(/Could not read the secret/).waitFor();
  await click("Disconnect");
  const connect = page.getByRole("button", { name: "Continue with Google" });
  await connect.waitFor();
  assert.ok(await connect.isDisabled());
  await click("Retry secret check");
  await page.getByText("Google client secret saved on this PC.").waitFor();
  assert.ok(await connect.isEnabled());
});

async function alpha(t, options) {
  const app = await desktop(t, options);
  await app.click("Texts");
  await app.page.locator('[data-item-id="thread-1"]').click();
  await app.reply.fill("Alpha draft");
  return app;
}

test("a rejected switch removes the previous conversation and disables sending", async t => {
  const { page, click, reply, sends } = await alpha(t, { rejectBeta: true });
  await click("Next item");
  await page.getByText("Error: Beta timeout").waitFor();
  assert.equal(await page.getByText("Alpha only").count(), 0);
  assert.equal(await reply.count(), 0);
  assert.equal(await page.getByRole("button", { name: "Send reply" }).count(), 0);
  assert.deepEqual(await sends(), []);
});

test("an unconfirmed draft and warning never follow a successful switch", async t => {
  const { page, click, reply, sends } = await alpha(t);
  await click("Send reply");
  await page.getByText(/Not confirmed/).waitFor();
  await click("Next item");
  await page.getByText("Beta only").waitFor();
  assert.equal(await reply.inputValue(), "");
  assert.equal(await page.getByText(/Not confirmed/).count(), 0);
  await page.getByRole("heading", { name: "Beta" }).waitFor();
  await reply.fill("Beta reply");
  await click("Send reply");
  await page.getByText("Send status: sent.").waitFor();
  assert.deepEqual(await sends(), [
    { handle: "/web/u/0", selection:"a", conversationId: "1", text: "Alpha draft" },
    { handle: "/web/u/0", selection:"b", conversationId: "2", text: "Beta reply" },
  ]);
});

test("sign-out clears a draft even when the next session reuses a conversation ID", async t => {
  const { page, click, reply } = await alpha(t);
  await click("Connections");
  await click("Sign out");
  await page.getByText("Signed out", { exact: true }).waitFor();
  await page.evaluate(() => { window.helperState = "ready"; });
  await click("Refresh status");
  await click("Texts");
  await page.locator('[data-item-id="thread-1"]').click();
  await page.getByText("Alpha only").waitFor();
  assert.equal(await reply.inputValue(), "");
});

test("a delayed read cannot restore a conversation after session loss", async t => {
  const { page, click, reply } = await alpha(t, { delayBeta: true });
  await click("Next item");
  await page.waitForFunction(() => !!window.releaseBeta);
  assert.equal(await reply.count(), 0);
  await click("Connections");
  await page.evaluate(() => { window.helperState = "signed_out"; });
  await page.getByText("Signed out", { exact: true }).waitFor();
  await page.evaluate(() => window.releaseBeta());
  await page.locator("button:enabled", { hasText: "Refresh status" }).waitFor();
  assert.equal(await page.getByText("Beta only").count(), 0);
  assert.equal(await reply.count(), 0);
});

test("a refreshed list from another account invalidates the draft even for the same ID", async t => {
  const { page, click, reply } = await alpha(t);
  await page.evaluate(() => { window.accountPath = "/web/u/1"; });
  await click("Connections");
  await click("Refresh status");
  await click("Texts");
  await page.locator('[data-item-id="thread-1"]').click();
  await page.getByText("Alpha only").waitFor();
  assert.equal(await reply.inputValue(), "");
});

test("session loss during send preserves only the uncertainty warning", async t => {
  const { page, click, reply, sends } = await alpha(t, { delaySend: true });
  await click("Send reply");
  await page.waitForFunction(() => !!window.releaseSend);
  await page.evaluate(() => { window.helperState = "stopped"; });
  await page.getByText("Texts · Stopped").waitFor();
  await page.evaluate(() => window.releaseSend());
  await page.getByText(/Not confirmed/).waitFor();
  assert.equal(await reply.count(), 0);
  assert.equal(await page.getByText("Alpha only").count(), 0);
  assert.equal((await sends()).length, 1);
});

test("first run shows the Google Messages account-risk warning until it is acknowledged", async t => {
  const { page, click } = await desktop(t, { riskAcknowledged: false });
  await page.getByRole("heading", { name: "Google Messages account risk" }).waitFor();
  await page.getByText(/Terms of Service and can put the Google account at risk/).waitFor();
  await page.getByText(/sends a text only when you choose/).waitFor();
  const notifications = page.getByLabel("Notifications", { exact: true });
  await click("Settings");
  await notifications.uncheck();
  await click("Connections");
  await click("I understand the account risk");
  await page.getByRole("heading", { name: "Google Messages account risk" }).waitFor({ state: "hidden" });
  assert.equal(await page.evaluate(() => window.riskAcknowledged), true);
  await page.getByText(/Sends stay under your control/).waitFor();
  await click("Settings");
  assert.equal(await notifications.isChecked(), false);
  assert.deepEqual(await page.evaluate(() => window.patches), []);
});

test("the account-risk warning remains if the acknowledgment cannot be saved", async t => {
  const { page, click } = await desktop(t, { riskAcknowledged: false, failAcknowledgment: true });
  await click("I understand the account risk");
  await page.getByText(/Could not save acknowledgment/).waitFor();
  assert.ok(await page.getByRole("button", { name: "I understand the account risk" }).isEnabled());
});

test("incoming storage failures are visible in the desktop", async t => {
  const warning = "Incoming messages not saved this session: 1. Check Google Messages.";
  const { page } = await desktop(t, { warning });
  assert.equal(await page.getByRole("alert").innerText(), warning);
});

async function eventForm(t, calendar) {
  const { page, click } = await desktop(t, { calendar });
  await click("Schedule");
  await click("New event");
  await page.getByLabel("Title", { exact: true }).fill("Review");
  await page.getByLabel("Start", { exact: true }).fill("2030-01-03T10:00");
  await page.getByLabel("End", { exact: true }).fill("2030-01-03T11:00");
  return {
    page, click,
    minutes: page.getByLabel("Local reminder, minutes before"),
    create: page.getByRole("button", { name: "Create event and reminder" }),
  };
}

test("invalid reminders never create an event, local retries reuse the confirmed event", async t => {
  const { page, click, minutes, create } = await eventForm(t, "partial");
  for (const invalid of ["", "-1", "1.5", "10081"]) {
    await minutes.fill(invalid);
    await create.click();
    await page.getByText(/whole number of reminder minutes/).waitFor();
  }
  assert.equal(await page.evaluate(() => window.creates.length), 0);
  await minutes.fill("5");
  await create.click();
  await page.getByText(/Google created/).waitFor();
  assert.ok(await create.isDisabled());
  await minutes.fill("30");
  await click("Retry local reminder");
  await page.getByText(/Scheduled the reminder/).waitFor();
  const [creates, retries] = await page.evaluate(() => [window.creates, window.retries]);
  assert.equal(creates.length, 1);
  assert.deepEqual(retries, [{ event: { ...creates[0], id: "confirmed" }, reminderMinutes: 5 }]);
});

test("an uncertain calendar submission warns before any manual resubmission", async t => {
  const { page, create } = await eventForm(t, "uncertain");
  await create.click();
  await page.getByText(/Check Google Calendar before trying again/).waitFor();
  assert.deepEqual(await page.evaluate(() => [window.creates.length, window.retries.length]), [1, 0]);
});

test("failed calendar reconnection asks for verification without assuming which account is active", async t => {
  const { page, click } = await desktop(t, { calendar: "connected" });
  await click("Connect Google Calendar");
  await page.getByText(/Verify the active Google account/).waitFor();
  await page.getByText(/No fresh refresh token/).waitFor();
  assert.equal(await page.evaluate(() => window.creates.length), 0);
});

test("export requires an explicit key choice and cancellation does nothing", async t => {
  const { page, click } = await desktop(t, { view: "Settings" });
  for (const choice of ["Cancel", "Export without secrets", "Export with secrets"]) {
    await click("Export settings");
    await page.getByRole("dialog").getByText(/plain text/).waitFor();
    await click(choice);
  }
  assert.deepEqual(await page.evaluate(() => window.exports), [false, true]);
});

test("import updates the draft and shows only reported warnings, reset requires confirmation", async t => {
  for (const warnings of [[], ["Missing chatModel. Used the default."]]) {
    const { page, click } = await desktop(t, {
      view: "Settings", importReport: { settings: { notificationsEnabled: false }, warnings },
    });
    await click("Import settings");
    await click("Choose file to import");
    const notifications = page.getByLabel("Notifications", { exact: true });
    assert.equal(await notifications.isChecked(), false);
    assert.equal(await page.getByText("Import warnings").count(), warnings.length);
    await click("Reset settings");
    await click("Cancel");
    assert.equal(await notifications.isChecked(), false);
    await click("Reset settings");
    await click("Restore defaults");
    assert.equal(await notifications.isChecked(), true);
    assert.equal(await page.getByText("Import warnings").count(), 0);
  }
});

test("schema fields render in order and only edited preferences are submitted on Save", async t => {
  const custom = structuredClone(schema);
  custom.groups.push({ id: "future", label: "Future", settings: [
    { id: "sample", type: "text", label: "Sample field", default: "example" },
  ] });
  const { page, click } = await desktop(t, { view: "Settings", schema: custom });
  const sample = page.getByLabel("Sample field");
  assert.equal(await sample.inputValue(), "example");
  await sample.fill("updated");
  await page.getByLabel("Local classifier", { exact: false }).check();
  await page.getByLabel("Notifications", { exact: true }).uncheck();
  await page.getByLabel("Launch at login").check();
  await page.getByLabel("Launch at login").uncheck();
  assert.deepEqual(await page.evaluate(() => window.patches), []);
  await click("Save settings");
  assert.deepEqual(await page.evaluate(() => window.patches), [
    { sample: "updated", notificationsEnabled: false, classifierBackend: "local" },
  ]);
});

test("assistant schema preserves the Ollama suggestion and submits a patch", async t => {
  const { page, click } = await desktop(t, { assistant: true });
  await page.getByLabel("Ollama (local)").check();
  assert.equal(await page.getByLabel("Base URL").inputValue(), "http://127.0.0.1:11434/v1");
  await page.getByLabel("Model id", { exact: true }).fill("model-a");
  await click("Save chat settings");
  assert.deepEqual(await page.evaluate(() => window.patches), [
    { chatProvider: "ollama", chatBaseUrl: "http://127.0.0.1:11434/v1", chatModel: "model-a" },
  ]);
});

test("theme follows the OS until overridden and supports discard, save and reset", async t => {
  const { page, click } = await desktop(t, { view: "Settings" });
  const theme = value => page.locator('html[data-theme="' + value + '"]').waitFor();
  await page.emulateMedia({ colorScheme: "dark" });
  await theme("dark");
  await page.getByLabel("Light", { exact: true }).check();
  await theme("light");
  await click("Discard");
  await theme("dark");
  await page.getByLabel("Dark", { exact: true }).check();
  await click("Save settings");
  assert.deepEqual(await page.evaluate(() => window.patches), [{ theme: "dark" }]);
  await page.emulateMedia({ colorScheme: "light" });
  await theme("dark");
  await click("Reset settings");
  await click("Restore defaults");
  await theme("light");
});

test("preview preserves reading order, counts and per-recipient drafts without sending", async t => {
  const { page, click, sends } = await desktop(t, { view: "Settings", preview: true });
  await page.setViewportSize({ width: 1280, height: 860 });
  const preview = page.getByRole("dialog");
  await preview.getByRole("heading", { name: "Today", exact: true }).waitFor();
  await preview.getByRole("heading", { name: "Up next" }).waitFor();
  const rows = preview.locator("[data-item-id]");
  await page.keyboard.press("F6");
  assert.ok(await preview.locator("nav").evaluate(el => el.contains(document.activeElement)));
  await click("Copy code");
  await preview.getByText("Copied (demo)").waitFor();
  assert.equal(await rows.count(), 5);
  await preview.getByRole("button", { name: "Reply", exact: true }).first().click();
  await preview.getByText("2 of 5").waitFor();
  await click("Suggest 15:30");
  await click("Suggest 15:30");
  await preview.getByRole("button", { name: "Insert at cursor" }).waitFor();
  await click("Cancel");
  const draft = preview.getByRole("textbox");
  assert.equal(await draft.inputValue(), "Would 15:30 work instead?");
  await click("Next item");
  await preview.getByRole("heading", { name: "Northline" }).waitFor();
  await click("Next item");
  assert.equal(await draft.inputValue(), "");
  await click("Previous item");
  await click("Previous item");
  assert.equal(await draft.inputValue(), "Would 15:30 work instead?");
  for (const width of [760, 480]) {
    await page.setViewportSize({ width, height: 560 });
    await page.emulateMedia({ colorScheme: "dark" });
    assert.ok(await draft.isVisible());
    assert.ok(await preview.getByRole("main").evaluate(el => el.scrollWidth <= el.clientWidth));
    await click("Details");
    await preview.getByText("Time conflict").waitFor();
    await page.keyboard.press("Escape");
    assert.ok(await draft.isVisible());
  }
  await page.keyboard.press("Alt+ArrowLeft");
  await preview.getByText("2 need attention", { exact: false }).waitFor();
  assert.equal(await rows.count(), 2);
  await page.keyboard.press("Control+k");
  await page.keyboard.type("Maya");
  await preview.locator('[data-item-id="maya"]').click();
  assert.equal(await draft.inputValue(), "Would 15:30 work instead?");
  assert.deepEqual(await sends(), []);
});

test("preview drops text samples as soon as the plugin loses its connection", async t => {
  const { page } = await desktop(t, { view: "Settings", preview: true });
  const preview = page.getByRole("dialog");
  await preview.locator('[data-item-id="maya"]').waitFor();
  await page.evaluate(() => { window.helperState = "stopped"; });
  await preview.locator('[data-item-id="maya"]').waitFor({ state: "detached" });
  assert.equal(await preview.getByText("Texts", { exact: true }).count(), 0);
  await preview.getByRole("heading", { name: "Today", exact: true }).waitFor();
});

test("base installation has no text navigation, search results or live controls", async t => {
  const {page,click} = await desktop(t, { absent: true, view: "Settings", preview: true, riskAcknowledged: false });
  const preview = page.getByRole("dialog");
  await preview.waitFor();
  assert.equal(await preview.getByText("Texts", {exact:true}).count(), 0);
  assert.equal(await preview.getByText("Maya Chen").count(), 0);
  await page.keyboard.press("Control+k");
  await page.keyboard.type("Maya");
  assert.equal(await preview.getByText("Maya Chen").count(), 0);
  await page.keyboard.press("Escape");
  await click("Connections");
  assert.equal(await page.getByText(/Google Messages account risk|Messages helper|SMS rules|List conversations|Open Google Messages|Helper path/).count(), 0);
});

test("a read-only provider never exposes a composer or incoming rules", async t => {
  const {page,click,reply} = await desktop(t, {readOnly:true});
  await click("Texts");
  await page.locator('[data-item-id="thread-1"]').click();
  await page.getByText("Alpha only").waitFor();
  assert.equal(await reply.count(), 0);
  assert.equal(await page.getByText("SMS rules").count(), 0);
});

function live() {
  const receivedAt = new Date().toISOString();
  return {
    workspace: true,
    gmail: {
      connected: true, email: "test@example.org",
      messages: [
        { uid: 7, sender: "Lab <info@example.org>", subject: "Sign in", snippet: "Verification code 325-987",
          otp: "325987", action: "otp", receivedAt },
        { uid: 8, sender: "Office", subject: "Lunch", snippet: "Bring snacks", action: "notify", receivedAt },
        { uid: 9, sender: "Offers", subject: "Deals", snippet: "Last chance", action: "silence", receivedAt },
        { uid: 10, sender: "Reports", subject: "Quarterly", snippet: "Read report", action: "notify", receivedAt: "2024-01-08T09:45:00Z" },
      ],
      rules: [{ id: 1, action: "silence", field: "from", pattern: "sales@example.org" }],
    },
    incoming: [{ id: 7, conversationId: "2", sender: "Beta", body: "Your code is 835219", otp: "835219",
      action: "otp", filterSource: "rule", receivedAt }],
    calendar: "connected",
    events: [
      { id: "e1", title: "Studio booking", description: "Conference room B",
        start: "2030-01-03T09:30:00Z", end: "2030-01-03T10:00:00Z" },
      { id: "e2", title: "Site visit", description: "Tour",
        start: "2030-01-03T10:30:00Z", end: "2030-01-03T11:00:00Z" },
    ],
    reminders: [{ id: 1, title: "Studio reminder", fireAt: "2030-01-03T09:20:00Z" }],
  };
}

test("live Today, masked clipboard actions, search and scoped mail rules use the loaded inbox", async t => {
  const { page, click } = await desktop(t, { ...live(), copyFailed: true });
  const main = page.getByRole("main");
  const row = id => main.locator('[data-item-id="' + id + '"]');
  await row("incoming-7").waitFor();
  await row("mail-7").waitFor();
  assert.equal(await main.locator("[data-item-id]").count(), 3);
  assert.doesNotMatch(await page.locator("body").innerText(), /Harbor Bank|Preview|325-987|835219|All unread|Voicemail/);
  const copy = main.locator("li").filter({ hasText: "Lab" }).getByRole("button", { name: "Copy code" });
  await copy.click();
  await main.getByText(/Copy failed/).waitFor();
  await copy.click();
  await main.getByText("Code copied.").waitFor();
  assert.deepEqual(await page.evaluate(() => window.copies), ["325987"]);
  await main.getByText("Code copied.").waitFor({ state: "hidden" });
  await click("Mail");
  await click("Refresh mail");
  assert.equal(await main.locator("[data-item-id]").count(), 4);
  await page.keyboard.press("Control+k");
  await page.keyboard.type("verification");
  assert.doesNotMatch(await main.innerText(), /325-987|325987/);
  await row("mail-7").click();
  await main.getByText(/Email snippet · test@example.org/).waitFor();
  await click("Silence sender");
  assert.equal(await page.evaluate(() => window.actions.length), 1);
  await click("Apply rule");
  await page.keyboard.press("Alt+ArrowLeft");
  assert.equal(await page.getByRole("searchbox").inputValue(), "verification");
  assert.ok(await row("mail-7").evaluate(el => el === document.activeElement));
  await click("Rules & filtering");
  await click("Remove");
  assert.deepEqual(await page.evaluate(() => window.actions.map(([name, args]) => [name, args ?? null])), [
    ["mail_refresh", {}],
    ["mail_one_click_rule", { account: "test@example.org", sender: "Lab <info@example.org>", action: "silence" }],
    ["mail_delete_rule", { account: "test@example.org", id: 1 }],
  ]);
});

test("incoming texts use their own OTP, sender rule and matching listed conversation", async t => {
  const { page, click, sends, reply } = await desktop(t, live());
  await page.locator('[data-item-id="incoming-7"]').click();
  await page.getByText("Current action · otp · rule").waitFor();
  await click("Copy code");
  await click("Always notify");
  await click("Apply rule");
  assert.deepEqual(await page.evaluate(() => [window.copies, window.actions]), [
    ["835219"], [["sms_one_click_rule", { handle: "/web/u/0", sender: "Beta", action: "notify" }]],
  ]);
  await click("Find conversation");
  await click("Open conversation with Beta");
  await page.getByLabel("Reply to Beta · Google Messages").waitFor();
  await reply.fill("Confirm the studio");
  await page.keyboard.press("Enter");
  assert.deepEqual(await sends(), []);
  await click("Send reply");
  await page.getByText("Send status: sent.").waitFor();
  assert.deepEqual(await sends(), [
    { handle: "/web/u/0", conversationId: "2", selection: "b", text: "Confirm the studio\n" },
  ]);
});

test("live agenda, event details, reminders and both assistant shortcuts use host data", async t => {
  const { page, click } = await desktop(t, live());
  await click("View event");
  await page.getByRole("main").getByText("Conference room B").waitFor();
  await click("Next item");
  await page.getByRole("main").getByText("Tour").waitFor();
  await click("Open schedule →");
  await page.locator('[data-item-id="event-e2"]').waitFor();
  await click("Reminders");
  await page.getByText("Studio reminder").waitFor();
  await click("Ask assistant");
  await click("Assistant");
  assert.deepEqual(await page.evaluate(() => window.actions.map(([name]) => name)), ["open_assistant", "open_assistant"]);
  assert.deepEqual(await page.evaluate(() => window.creates), []);
});

test("disconnect invalidates a pending agenda and changing mailbox clears the reader and query", async t => {
  const { page, click } = await desktop(t, { ...live(), delayEvents: true });
  await page.waitForFunction(() => !!window.releaseEvents);
  await click("Connections");
  await click("Disconnect");
  await page.getByText("Google Calendar is disconnected.").waitFor();
  await page.evaluate(() => window.releaseEvents());
  await page.getByRole("searchbox").fill("Office");
  await page.locator('[data-item-id="mail-8"]').click();
  await page.evaluate(() => { window.mailbox = { email: "second@example.org", connected: true }; });
  await page.getByRole("heading", { name: "Office" }).waitFor({ state: "detached" });
  assert.equal(await page.getByRole("searchbox").inputValue(), "");
  assert.doesNotMatch(await page.locator("body").innerText(), /Studio booking|Office|Bring snacks/);
});

test("live drafts require a fresh read of the same recipient, and uncertain sends cannot be retried", async t => {
  const { page, click, reply, sends } = await alpha(t);
  await click("Next item");
  assert.equal(await reply.inputValue(), "");
  await click("Previous item");
  assert.equal(await reply.inputValue(), "Alpha draft");
  for (const width of [1280, 760, 480]) {
    await page.setViewportSize({ width, height: 560 });
    assert.ok(await page.getByRole("main").evaluate(el => el.scrollWidth <= el.clientWidth));
    assert.ok(await page.getByRole("button", { name: "Send reply" }).evaluate(el => el.getBoundingClientRect().bottom < innerHeight - 28));
  }
  await click("Send reply");
  await page.getByText(/Not confirmed/).waitFor();
  assert.ok(await reply.isDisabled());
  assert.ok(await page.getByRole("button", { name: "Send reply" }).isDisabled());
  await page.keyboard.press("Alt+ArrowLeft");
  await page.locator('[data-item-id="thread-1"]').click();
  assert.equal(await reply.inputValue(), "");
  assert.equal((await sends()).length, 1);
});

test("bounded conversation pages keep drafts only for the same verified recipient", async t => {
  const { page, click, reply } = await alpha(t);
  const row = page.locator('[data-item-id="thread-1"]');
  await page.keyboard.press("Alt+ArrowLeft");
  await page.evaluate(() => { window.listedNames = []; });
  await click("List conversations");
  await row.waitFor({ state: "detached" });
  await page.evaluate(() => { window.listedNames = ["Alpha"]; });
  await click("List conversations");
  await row.click();
  assert.equal(await reply.inputValue(), "Alpha draft");
  await page.keyboard.press("Alt+ArrowLeft");
  await page.evaluate(() => { window.listedNames = [" "]; });
  await click("List conversations");
  assert.equal(await row.locator("strong").innerText(), "1");
  await row.click();
  assert.equal(await page.getByLabel("Reply to 1 · Google Messages").inputValue(), "");
});

test("a failed send remains visible over a long list even after leaving the reader", async t => {
  const { page, click, sends, reply } = await alpha(t, { delaySend: true, sendStatus: "failed" });
  await click("Send reply");
  await page.waitForFunction(() => !!window.releaseSend);
  await click("Connections");
  await page.evaluate(() => window.releaseSend());
  const alert = page.getByRole("alert").filter({ hasText: "A text failed to send" });
  await alert.waitFor();
  assert.ok(await alert.evaluate(el => el.parentElement.clientHeight >= el.offsetHeight));
  await click("Dismiss");
  await click("Texts");
  await page.locator('[data-item-id="thread-1"]').click();
  assert.equal(await reply.inputValue(), "Alpha draft");
  assert.equal((await sends()).length, 1);
});

test("a late failed receipt shows no old recipient or draft after reconnect", async t => {
  const { page, click, sends, reply } = await alpha(t, { delaySend: true, sendStatus: "failed" });
  await click("Send reply");
  await page.waitForFunction(() => !!window.releaseSend);
  await page.evaluate(() => { window.accountPath = "/web/u/1"; window.dispatchEvent(new Event("focus")); });
  await page.getByRole("heading", { name: "Texts", exact: true }).waitFor();
  await page.evaluate(() => window.releaseSend());
  await page.getByText(/A text failed to send/).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /Alpha/);
  assert.equal(await reply.count(), 0);
  assert.equal((await sends()).length, 1);
});

test("a mail search result opened from Texts survives plugin loss", async t => {
  const { page, click } = await desktop(t, live());
  await click("Texts");
  await page.getByRole("searchbox").fill("Office");
  await page.locator('[data-item-id="mail-8"]').click();
  await page.evaluate(() => { window.helperState = "stopped"; window.dispatchEvent(new Event("focus")); });
  await page.getByText("Texts · Stopped").waitFor();
  assert.ok(await page.getByRole("heading", { name: "Office" }).isVisible());
  await page.keyboard.press("Alt+ArrowLeft");
  await page.getByRole("heading", { name: "Today", exact: true }).waitFor();
});

test("a mail account change cannot dismiss an active text draft", async t => {
  const { page, reply } = await alpha(t, live());
  await page.evaluate(() => { window.mailbox = {}; });
  await page.getByText("Gmail · disconnected", { exact: true }).waitFor();
  assert.equal(await reply.inputValue(), "Alpha draft");
});

test("a status retry after event creation keeps reminder-only recovery", async t => {
  const { page, click } = await desktop(t, { pilot: true, calendar: "partial" });
  await click("Schedule");
  await click("New event");
  await page.getByLabel("Title", { exact: true }).fill("Recovery");
  await page.getByLabel("Start", { exact: true }).fill("2030-01-03T10:00");
  await page.getByLabel("End", { exact: true }).fill("2030-01-03T11:00");
  await click("Create event and reminder");
  await page.getByText(/Google created/).waitFor();
  await page.evaluate(() => { window.calendarUnavailable = true; });
  await click("Schedule");
  await click("Refresh calendar");
  await click("Connections");
  await page.evaluate(() => { window.calendarUnavailable = false; });
  await click("Retry Calendar status");
  await click("Event saved · Resolve local reminder →");
  await click("Retry local reminder");
  assert.deepEqual(await page.evaluate(() => [window.creates.length, window.retries.length]), [1, 1]);
});

test("a Calendar disconnect clears the previous Google authorization report", async t => {
  const { page, click } = await desktop(t, { pilot: true });
  await click("Continue with Google");
  const report = page.getByText("Gmail and Calendar", { exact: true });
  await report.waitFor();
  await click("Disconnect");
  await page.getByRole("button", { name: "Connect Calendar", exact: true }).waitFor();
  assert.equal(await report.count(), 0);
});

test("Up next drops ended events on focus even without a network refresh", async t => {
  const { page } = await desktop(t, live());
  await page.getByRole("heading", { name: "Studio booking" }).waitFor();
  await page.clock.setFixedTime(new Date("2030-01-03T10:10:00Z"));
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await page.getByRole("heading", { name: "Site visit" }).waitFor();
  assert.equal(await page.getByText("Studio booking").count(), 0);
});
