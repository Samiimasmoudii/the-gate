#!/usr/bin/env bash
# Build the speech engine image. Downloads about 1.3 GB the first time.
set -euo pipefail
exec podman build -t the-gate-speech -f "$(dirname "$0")/Containerfile" "$(dirname "$0")"
