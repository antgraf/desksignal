#!/usr/bin/env bash
# Builds the Windows zip a friend installs: DeskSignal.exe plus the Messages helper.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

export XWIN_CACHE_DIR="${XWIN_CACHE_DIR:-$root/.xwin-cache}"
# The public zip uses advanced setup. Never embed a private pilot's Google client.
unset DESKSIGNAL_GOOGLE_CLIENT_ID DESKSIGNAL_GOOGLE_CLIENT_SECRET
python3 "$root/scripts/collect-licenses.py"
npm run build --prefix ui
npx tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc --no-bundle -- --locked

out="$root/dist/desksignal-win"
rm -rf "$out"
mkdir -p "$out"
exe="$root/target/x86_64-pc-windows-msvc/release/desksignal.exe"
if [[ ! -f "$exe" ]]; then
  echo "DeskSignal.exe was not produced at $exe" >&2
  exit 1
fi
cp "$exe" "$out/DeskSignal.exe"

loader="$root/target/x86_64-pc-windows-msvc/release/WebView2Loader.dll"
if [[ -f "$loader" ]]; then
  cp "$loader" "$out/WebView2Loader.dll"
fi

helper_src="${DESKSIGNAL_HELPER_EXE:-}"
if [[ -z "$helper_src" && -f "$root/sms-web-helper/dist/desksignal-messages/desksignal-messages.exe" ]]; then
  helper_src="$root/sms-web-helper/dist/desksignal-messages/desksignal-messages.exe"
fi
if [[ -z "$helper_src" || ! -f "$helper_src" ]]; then
  echo "Messages helper exe not found. Build sms-web-helper or set DESKSIGNAL_HELPER_EXE." >&2
  exit 1
fi
cp "$helper_src" "$out/desksignal-messages.exe"
cp "$root/docs/install.md" "$out/README.md"
cp "$root/LICENSE" "$out/LICENSE"
cp "$root/NOTICE" "$out/NOTICE"
cp "$root/THIRD_PARTY_NOTICES.md" "$out/THIRD_PARTY_NOTICES.md"
mkdir -p "$out/licenses"
cp -R "$root/licenses/." "$out/licenses/"

python3 - <<PY
import zipfile
from pathlib import Path
out = Path("$out")
archive = Path("$root/dist/desksignal-win-x64.zip")
with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as zf:
    for path in sorted(out.rglob("*")):
        if path.is_file():
            zf.write(path, path.relative_to(out).as_posix())
PY
echo "wrote $root/dist/desksignal-win-x64.zip"
