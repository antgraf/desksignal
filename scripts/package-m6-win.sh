#!/usr/bin/env bash
# Builds the Windows M6 zip: standalone DeskSignal.exe.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

export XWIN_CACHE_DIR="${XWIN_CACHE_DIR:-$root/.xwin-cache}"
npm run build --prefix ui
npx tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc --no-bundle

out="$root/dist/desksignal-m6"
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

python3 - <<PY
import zipfile, tomllib
from pathlib import Path
out = Path("$out")
release = tomllib.loads(Path("Cargo.toml").read_text())["workspace"]["package"]["version"]
archive = Path("$root/dist") / f"DeskSignal-{release}-win-x64.zip"
with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as zf:
    for name in ("DeskSignal.exe", "WebView2Loader.dll"):
        if (out / name).is_file():
            zf.write(out / name, name)
print(archive)
PY
