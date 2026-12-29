#!/usr/bin/env bash
# Historical command kept for host-only builds.
set -euo pipefail
exec bash "$(dirname "$0")/package-win.sh"
