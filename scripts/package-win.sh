#!/usr/bin/env bash
# Builds the Windows host zip. Use --with-messages to also package the optional plugin.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

export XWIN_CACHE_DIR="${XWIN_CACHE_DIR:-$root/.xwin-cache}"
# An unset ID selects the built-in pilot. The public zip uses advanced setup.
export DESKSIGNAL_GOOGLE_CLIENT_ID=''
unset DESKSIGNAL_GOOGLE_CLIENT_SECRET
if [[ $# -gt 1 || ( $# -eq 1 && "$1" != "--with-messages" ) ]]; then
  echo "Usage: $0 [--with-messages]" >&2
  exit 2
fi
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

cp "$root/docs/install.md" "$out/README.md"
cp "$root/LICENSE" "$out/LICENSE"
cp "$root/NOTICE" "$out/NOTICE"
cp "$root/THIRD_PARTY_NOTICES.md" "$out/THIRD_PARTY_NOTICES.md"
mkdir -p "$out/licenses"
cp -R "$root/licenses/." "$out/licenses/"

python3 - "$out" "$@" <<'PY'
import json, sys, tomllib, zipfile
from pathlib import Path

out = Path(sys.argv[1])
version = tomllib.loads(Path("Cargo.toml").read_text())["workspace"]["package"]["version"]
archive = out.parent / f"DeskSignal-{version}-win-x64.zip"
with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as zf:
    for path in sorted(out.rglob("*")):
        if path.is_file():
            zf.write(path, path.relative_to(out).as_posix())
print("wrote", archive)

if "--with-messages" in sys.argv[2:]:
    manifest = Path("sms-web-helper/plugin.json")
    release = json.loads(manifest.read_text())["release"]
    binary = manifest.parent / "dist/desksignal-messages/desksignal-messages.exe"
    prefix = "plugins/google.messages/"
    archive = out.parent / f"DeskSignal-google.messages-{release}-win-x64.zip"
    with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        zf.write(binary, prefix + binary.name)
        zf.write(manifest, prefix + manifest.name)
        for path in [out/"LICENSE", out/"NOTICE", out/"THIRD_PARTY_NOTICES.md", *sorted((out/"licenses").rglob("*"))]:
            if path.is_file():
                zf.write(path, prefix + path.relative_to(out).as_posix())
    print("wrote", archive)
PY
