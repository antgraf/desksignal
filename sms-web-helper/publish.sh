#!/usr/bin/env bash
# Builds dist/desksignal-messages-win-x64.zip. Works on Windows (Git Bash) and Linux.
set -euo pipefail
cd "$(dirname "$0")"
for project in Helper Sample; do
  dotnet publish "src/$project" -c Release -r win-x64 --self-contained -o dist/desksignal-messages \
    -p:PublishSingleFile=true -p:IncludeNativeLibrariesForSelfExtract=true \
    -p:EnableCompressionInSingleFile=true -p:DebugType=none
done
cp README.md dist/desksignal-messages/
cd dist/desksignal-messages
python3 -m zipfile -c ../desksignal-messages-win-x64.zip desksignal-messages.exe desksignal-messages-sample.exe README.md
