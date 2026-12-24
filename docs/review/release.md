# Windows delivery and verification

Open findings from source inspection of `7dfaeaa`. Paths start at the repository root. The proposed tests below require no live Google account except for the explicitly deferred phone exercise.

## REL-1 · P2 · The default build can ship without Messages

**Evidence.** Follow the root README's Desktop app commands on a clean machine. `src-tauri/tauri.conf.json` selects NSIS with no helper resource or external binary. The build command only builds the UI before Tauri. `scripts/package-m4-win.sh:26–36` explicitly stages a separately published helper for the zip. Without that file or an override, `crates/desksignal-core/src/sms/helper.rs:499–508` reports `helper_missing`. Testing next to a developer copy can mask this difference.

**Proposed change.** Designate supported artifacts in the README. For each full desktop artifact, publish the helper first using `sms-web-helper/publish.sh`, stage it where runtime lookup expects it and fail packaging when missing. Document prerequisites including cargo-xwin for the zip. Label any shell-only build explicitly.

**Acceptance.** On clean Windows x64 with WebView2, unpack or install each supported artifact outside the checkout with no overrides. Check the helper path and a successful status exchange before sign-in. Verify quit stops both processes. A missing input must fail the full build.

## REL-2 · P2 · Launch directory changes which helper is used

**Evidence.** With no override and no adjacent helper, `src-tauri/src/lib.rs:60–67` passes the process working directory to `resolve_helper_path` in `crates/desksignal-core/src/paths.rs:23–54`. The resolver automatically accepts a matching file there. A missing saved path also silently falls through. The selected program handles private message data. Its identity should be predictable across shortcuts and launch contexts.

**Proposed change.** Restrict production discovery to explicit absolute overrides and the installed helper. Surface invalid configuration and describe precedence in the setup guide. Keep development discovery explicit.

**Acceptance.** In a resolver unit test use temporary directories and inert placeholder files. A working-directory-only candidate must never be selected. Check valid explicit paths, missing saved paths, the installed path and path reporting in settings.

## REL-3 · P2 · A second desktop launch starts competing workers

**Evidence.** Launch twice under one Windows session, for example via login startup and a shortcut. `src-tauri/src/lib.rs:394–431,487–488` starts a supervisor and reminder loop per process. Only the helper has a single-instance mutex in `sms-web-helper/src/Helper/Program.cs:13–21`. A rejected child exits with `already_running`, and `crates/desksignal-core/src/sms/helper.rs:24,531–547` keeps trying after two-second delays. Two reminder workers can also select the same pending row before either records delivery in `crates/desksignal-core/src/calendar/reminders.rs:102–125`.

**Proposed change.** Acquire single-instance ownership for the desktop before starting workers. Forward a second launch to the first window and exit. Distinguish an independently running helper from a transient crash and avoid repeated launches while that conflict persists.

**Acceptance.** Race two desktop launches with one temporary profile. Observe one tray icon, one supervisor, one notification per due row and a focused existing window. Start the standalone helper first and verify a clear conflict without a restart loop. Check recovery after the owner exits.

## REL-4 · P2 · No automated project-wide regression check in the tree

**Evidence.** `git ls-files .github/workflows` is empty. The root and UI `package.json` files provide build scripts without UI behavior tests. The helper suites in `sms-web-helper/tests/Tests` and `sms-web-helper/page/test` exercise their own boundaries. All 35 tests passed while APP-1 reproduced in the built React UI. A build alone cannot detect the wrong recipient.

**Proposed change.** Add PR checks using locked dependencies on a Windows runner with Rust, Node, Chrome, .NET 10 and Tauri prerequisites. Run the commands in the [review index](README.md), add the APP-1 fixture to an automated UI suite and check the desktop build. Keep logs synthetic and report missing toolchains as failures.

**Acceptance.** Demonstrate separate test counts for each suite and a clean desktop build on a fresh checkout without credentials. Confirm a failing mock recipient assertion fails the job. Exercise a packaged artifact before release using REL-1.

## REL-5 · P2 · Recovery after sleep and phone disconnection remains unmeasured

**Evidence.** The [S0 report](../s0-sms-spike-report.md) covers a short phone session. The [M2 guide](../m2-windows-test.md) checks basic receive and reply. The [implementation plan](../desktop-assistant.plan.md) deliberately defers the day-long run. This is a validation gap, not an observed delivery failure.

**Proposed exercise.** When the prototype is ready, use an authorized test phone and test account with previews enabled, no competing browser and an identified Windows build. Over 24 hours include awake operation, sleep and resume, a disconnected phone and reconnection, and helper restart. Track synthetic sequence numbers before, during and after disruptions. Record elapsed recovery time, displayed states, missed or duplicate rows and notification counts. Keep profiles, numbers and message contents out of reports.

**Acceptance.** Add a dated result to the Windows test guide with build, OS, WebView2 version and outcomes per phase. Verify new traffic resumes after each disruption, document any off-line delivery limitations, and file reproducible discrepancies. Verify no automatic resend after an uncertain result. A missing phase stays explicitly untested.
