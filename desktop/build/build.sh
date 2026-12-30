#!/usr/bin/env bash
# Build The Gate inside a container. Usage: build/build.sh [cargo arguments, default: build --release]
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
podman image exists the-gate-build || podman build -t the-gate-build -f "$root/build/Containerfile" "$root/build"
[ $# -gt 0 ] || set -- build --release
podman run --rm --security-opt label=disable \
  -v "$root:/src" \
  -v the-gate-cargo:/usr/local/cargo/registry \
  the-gate-build cargo "$@"
