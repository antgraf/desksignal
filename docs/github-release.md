# GitHub release steps

Do not run these steps until Anton has approved the release. This document is the checklist. It does not create a tag or publish a release.

Repository: `https://github.com/antgraf/desksignal`

Proposed tag: `v0.1.0`

Proposed assets include `DeskSignal-0.1.0-win-x64.zip` and the optional `DeskSignal-google.messages-0.1.0-win-x64.zip`.

The host contains `DeskSignal.exe` and `README.md`. Package Messages separately from the same approved commit. Both archives include `LICENSE`, `NOTICE`, `THIRD_PARTY_NOTICES.md`, and `licenses/`.

## 1. Confirm the commit

1. The M7 pull request is merged to `main` only after Anton's explicit sign-off.
2. Record the merge commit SHA on `main`.
3. Confirm that SHA is still the tip of `origin/main`.
4. Confirm no GitHub release or `v0.1.0` tag already exists.

```bash
git fetch origin main
git checkout main
git pull origin main
git rev-parse HEAD
git tag -l 'v0.1.0'
```

## 2. Rebuild the zip from that commit

Use a clean checkout with the Windows cross-build tools, including Cargo, cargo-xwin, Node, .NET and Python 3.11 or later. Build both programs from the approved commit. The public zip uses advanced Google setup. Keep [pilot credentials](google-pilot.md) out of the release build.

```bash
git checkout <approved-sha>
npm ci
npm ci --prefix ui
unset DESKSIGNAL_HELPER_EXE
./sms-web-helper/publish.sh
bash scripts/package-win.sh --with-messages
```

`scripts/package-win.sh` writes `dist/DeskSignal-0.1.0-win-x64.zip`. With `--with-messages` it also writes `dist/DeskSignal-google.messages-0.1.0-win-x64.zip`. Verify both archives and publish their SHA-256 checksums. Check that

- `DeskSignal.exe` starts
- the host alone has no Messages controls or account warning
- extracting the second archive adds `plugins/google.messages/plugin.json` and `desksignal-messages.exe` in that subdirectory
- after restarting with the plugin, the first-run account-risk warning appears in **Today → Live controls** on a fresh profile
- `LICENSE` is MIT
- `THIRD_PARTY_NOTICES.md` and `licenses/` are present
- no `.env`, token, client secret, or `%LOCALAPPDATA%\DeskSignal` data is in the zip

Copy both zips to a known path before upload. Do not attach a milestone zip such as `desksignal-m6-win-x64.zip`.

## 3. Create the tag only after approval

```bash
git tag -a v0.1.0 <approved-sha> -m "DeskSignal 0.1.0"
git push origin v0.1.0
```

## 4. Publish the GitHub release

Use the notes in [`v0.1.0-release-notes.md`](v0.1.0-release-notes.md). Mark it as the latest release. Do not mark it as a prerelease unless Anton asks.

```bash
gh release create v0.1.0 dist/DeskSignal-0.1.0-win-x64.zip dist/DeskSignal-google.messages-0.1.0-win-x64.zip \
  --repo antgraf/desksignal \
  --title "DeskSignal 0.1.0" \
  --notes-file docs/v0.1.0-release-notes.md
```

Or in the GitHub web UI:

1. Open **Releases** → **Draft a new release**.
2. Choose tag `v0.1.0`.
3. Title: `DeskSignal 0.1.0`.
4. Paste the release notes.
5. Attach both proposed assets.
6. Publish.

## 5. Check the published release

1. The release page shows both proposed assets.
2. A friend can download the zip without cloning the repository.
3. The tag points at the approved `main` commit.
4. The install guide link in the notes opens `docs/install.md` on that tag.

## Do not

- Do not tag or publish from a pull-request branch.
- Do not upload secrets, helper profiles, or a zip built from an older helper.
- Do not enable auto-merge while waiting for sign-off.
