#!/usr/bin/env bash
# Runs install.sh as a new user inside a fresh Ubuntu container, then opens the window on a virtual screen.
# Usage: tests/clean-install.sh [output folder for the screenshot]
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
out="${1:-$root/app/target/clean-install}"
mkdir -p "$out"
# A container cannot easily build in a container, so the program is built here first.
"$root/build/build.sh"
podman run --rm -v "$root:/repo:ro" -v "$out:/out" docker.io/library/ubuntu:26.04 bash -euc '
  export DEBIAN_FRONTEND=noninteractive
  apt-get update -qq
  apt-get install -y -qq --no-install-recommends sudo >/dev/null
  useradd -m tester
  echo "tester ALL=(ALL) NOPASSWD: ALL" > /etc/sudoers.d/tester
  cp -r /repo /home/tester/the-gate
  cp /repo/app/target/release/the-gate /home/tester/built && rm -rf /home/tester/the-gate/app/target
  chown tester: /home/tester/built
  chown -R tester: /home/tester/the-gate
  su - tester -c "cd the-gate && ./install.sh --yes --no-voice --binary /home/tester/built"
  su - tester -c ".local/bin/the-gate version && .local/bin/the-gate snapshot >/dev/null && echo snapshot works"
  # Only for the test: a virtual screen to open the window on.
  apt-get install -y -qq --no-install-recommends xvfb xauth imagemagick fonts-dejavu-core >/dev/null
  su - tester -c "sed -i s/live/demo/ .config/the-gate/config.toml"
  su - tester -c "WEBKIT_DISABLE_DMABUF_RENDERER=1 LIBGL_ALWAYS_SOFTWARE=1 xvfb-run -a -s \"-screen 0 1440x900x24\" the-gate/tests/window-check.sh"
  cp /tmp/window.png /out/clean-install.png
  su - tester -c "cd the-gate && ./install.sh --uninstall && test ! -e .local/bin/the-gate && echo uninstall works"
'
echo "Screenshot: $out/clean-install.png"
