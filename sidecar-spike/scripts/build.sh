#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
mkdir -p dist
go test ./...
go vet ./...
go build -o dist/desksignal-sms ./cmd/desksignal-sms
GOOS=windows GOARCH=amd64 go build -o dist/desksignal-sms.exe ./cmd/desksignal-sms
chmod +x dist/desksignal-sms || true
ls -la dist/
echo "ok: linux + windows/amd64 binaries in dist/"
