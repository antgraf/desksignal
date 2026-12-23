#!/usr/bin/env bash
# Builds the Windows M4 zip: DeskSignal.exe plus the Messages helper.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

export XWIN_CACHE_DIR="${XWIN_CACHE_DIR:-$root/.xwin-cache}"
npm run build --prefix ui
npx tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc --no-bundle

out="$root/dist/desksignal-m4"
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
cp "$root/docs/m4-windows-test.md" "$out/README.md"

python3 - <<PY
import zipfile
from pathlib import Path
out = Path("$out")
archive = Path("$root/dist/desksignal-m4-win-x64.zip")
with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as zf:
    for name in ("DeskSignal.exe", "desksignal-messages.exe", "WebView2Loader.dll", "README.md"):
        path = out / name
        if path.is_file():
            zf.write(path, name)
PY
echo "wrote $root/dist/desksignal-m4-win-x64.zip"
