#!/usr/bin/env bash
# Installs The Gate for the current user. Run it from the repository:
#
#   ./install.sh                    everything, including voice mode
#   ./install.sh --no-voice         the window only, no speech models
#   ./install.sh --shortcut '<Super>space'   also bind "start listening" to a key (GNOME)
#   ./install.sh --silent-shortcut '<Shift><Super>j'   bind silent mode (no speaking or listening) to a key
#   ./install.sh --binary FILE      install a program you already built, instead of compiling here
#   ./install.sh --uninstall        remove what this script installed, your lists and layout included
#
# The program is compiled on your machine, in a podman container (a few minutes the first time).
#
# Add --yes to answer the questions with yes. System packages are the only step that uses sudo.
set -euo pipefail

root="$(cd "$(dirname "$0")" && pwd)"
bin="$HOME/.local/bin"
share="$HOME/.local/share"
conf="$HOME/.config/the-gate"
unit="$HOME/.config/systemd/user/the-gate.service"
voice=1; yes=0; binary=""; shortcut=""; silent_shortcut=""; uninstall=0

say() { printf '\033[1;34m::\033[0m %s\n' "$*"; }
warn() { printf '\033[1;33m!!\033[0m %s\n' "$*" >&2; }
die() { printf '\033[1;31mxx\033[0m %s\n' "$*" >&2; exit 1; }

while [ $# -gt 0 ]; do
  case "$1" in
    --no-voice) voice=0 ;;
    --yes|-y) yes=1 ;;
    --binary) binary="${2:?--binary needs the file to install}"; shift ;;
    --shortcut) shortcut="${2:?--shortcut needs a key, such as '<Super>space'}"; shift ;;
    --silent-shortcut) silent_shortcut="${2:?--silent-shortcut needs a key, such as '<Shift><Super>j'}"; shift ;;
    --uninstall) uninstall=1 ;;
    --help|-h) sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) die "Unknown option: $1 (see --help)" ;;
  esac
  shift
done

[ "$(id -u)" -ne 0 ] || die "Run this as your normal user, not as root or with sudo."

if [ "$uninstall" = 1 ]; then
  systemctl --user disable --now the-gate.service 2>/dev/null || true
  rm -f "$bin/the-gate" "$share/applications/the-gate.desktop" "$share/icons/hicolor/256x256/apps/the-gate.png" "$unit"
  # The lists of hidden and deleted entries, and the screen layout, go too.
  rm -rf "$share/the-gate" "${XDG_STATE_HOME:-$HOME/.local/state}/the-gate"
  schema=org.gnome.settings-daemon.plugins.media-keys
  for key in /org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/the-gate/ /org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/the-gate-silent/; do
    if command -v gsettings >/dev/null && list="$(gsettings get $schema custom-keybindings 2>/dev/null)" && [[ $list == *"$key"* ]]; then
      list="${list//"'$key', "/}"; list="${list//", '$key'"/}"; list="${list//"'$key'"/}"
      gsettings set $schema custom-keybindings "$list"
      gsettings reset-recursively "$schema.custom-keybinding:$key"
    fi
  done
  systemctl --user daemon-reload 2>/dev/null || true
  command -v podman >/dev/null && podman rmi -f the-gate-speech the-gate-build >/dev/null 2>&1 || true
  say "Removed, with your lists of hidden and deleted entries and your screen layout. Your settings in $conf are kept."
  exit 0
fi

[ -z "$binary" ] || [ -x "$binary" ] || die "$binary is not a program that can be run."

confirm() {
  [ "$yes" = 1 ] && return 0
  [ -t 0 ] || return 1
  read -r -p "$1 [Y/n] " a
  [ -z "$a" ] || [ "${a,,}" = y ] || [ "${a,,}" = yes ]
}

# ---- system packages ---------------------------------------------------------
if command -v apt-get >/dev/null; then
  pm=apt; runtime=(libwebkit2gtk-4.1-0 libgtk-3-0t64); tools=(podman uidmap pipewire-bin libnotify-bin)
  have() { dpkg-query -W -f='${Status}' "$1" 2>/dev/null | grep -q 'install ok installed'; }
  apt-cache show libgtk-3-0t64 >/dev/null 2>&1 || runtime=(libwebkit2gtk-4.1-0 libgtk-3-0)
  install_pkgs() { sudo apt-get update && sudo DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends "$@"; }
elif command -v dnf >/dev/null; then
  pm=dnf; runtime=(webkit2gtk4.1 gtk3); tools=(podman pipewire-utils libnotify)
  have() { rpm -q "$1" >/dev/null 2>&1; }
  install_pkgs() { sudo dnf install -y "$@"; }
elif command -v pacman >/dev/null; then
  pm=pacman; runtime=(webkit2gtk-4.1 gtk3); tools=(podman pipewire libnotify)
  have() { pacman -Qq "$1" >/dev/null 2>&1; }
  install_pkgs() { sudo pacman -S --needed --noconfirm "$@"; }
else
  pm=""; runtime=(); tools=()
  warn "Unknown package manager. Install WebKitGTK 4.1, GTK 3 and podman yourself."
fi

wanted=("${runtime[@]}")
[ "$voice" = 1 ] && wanted+=("${tools[@]}")
# Compiling needs podman, with or without voice.
if [ -z "$binary" ] && [ "$voice" = 0 ]; then
  wanted+=(podman)
  [ "$pm" = apt ] && wanted+=(uidmap)
fi
missing=()
for p in "${wanted[@]}"; do have "$p" || missing+=("$p"); done
if [ ${#missing[@]} -gt 0 ]; then
  say "Missing system packages: ${missing[*]}"
  confirm "Install them with sudo $pm?" || die "Install them, then run this again."
  install_pkgs "${missing[@]}" || die "The packages could not be installed."
fi

# ---- the program -------------------------------------------------------------
runs() { [ -x "$1" ] && "$1" version >/dev/null 2>&1; }
if [ -n "$binary" ]; then
  program="$(realpath "$binary")"
  runs "$program" || die "$binary does not start on this system."
else
  say "Compiling in a container (a few minutes the first time)"
  command -v podman >/dev/null || die "podman is needed to compile."
  "$root/build/build.sh"
  program="$root/app/target/release/the-gate"
  runs "$program" || die "The compiled program does not start on this system."
fi
mkdir -p "$bin" "$share/applications" "$share/icons/hicolor/256x256/apps" "$conf"
install -m 755 "$program" "$bin/the-gate"
install -m 644 "$root/app/icons/icon.png" "$share/icons/hicolor/256x256/apps/the-gate.png"
cat > "$share/applications/the-gate.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=The Gate
Comment=Your agents and machine at a glance
Exec=$bin/the-gate
Icon=the-gate
Categories=Utility;Development;
DESKTOP
if [ ! -f "$conf/config.toml" ]; then
  install -m 600 "$root/config.example.toml" "$conf/config.toml"
  [ "$voice" = 1 ] || sed -i '/^\[voice\]/,/^enabled/s/^enabled = true/enabled = false/' "$conf/config.toml"
elif [ "$voice" = 1 ] && sed -n '/^\[voice\]/,/^enabled/p' "$conf/config.toml" | grep -q '^enabled = false'; then
  warn "Voice is off in your settings. Set enabled = true under [voice] in $conf/config.toml."
fi

# ---- voice mode --------------------------------------------------------------
if [ "$voice" = 1 ]; then
  say "Building the speech engine (downloads about 1 GB the first time)"
  "$root/voice/build.sh" || die "The speech engine did not build. Run again, or use --no-voice."
  command -v claude >/dev/null || warn "Claude Code (the 'claude' command) was not found. Voice needs it to think: https://claude.com/claude-code"
  mkdir -p "$(dirname "$unit")"
  # The server must find claude wherever it was installed (npm, nvm and others).
  claude_dir="$(dirname "$(command -v claude || echo "$HOME/.local/bin/claude")")"
  cat > "$unit" <<UNIT
[Unit]
Description=The Gate: voice and notices
After=graphical-session.target

[Service]
ExecStart=%h/.local/bin/the-gate serve
Environment="PATH=$claude_dir:%h/.local/bin:/usr/local/bin:/usr/bin:/bin"
# Agents that are already running outlive a restart of the server.
KillMode=process
Restart=on-failure
RestartSec=5

[Install]
WantedBy=default.target
UNIT
  if systemctl --user daemon-reload 2>/dev/null; then
    # An upgrade: a running server must pick up the new program.
    systemctl --user try-restart the-gate.service 2>/dev/null || true
    if confirm "Start the voice server now and at every login?"; then
      systemctl --user enable --now the-gate.service
    else
      say "Start it later with: systemctl --user enable --now the-gate"
    fi
  else
    warn "No systemd user session here. Start the server with: the-gate serve"
  fi
fi

# ---- keyboard shortcuts ------------------------------------------------------
# bind NAME COMMAND KEY: a GNOME custom shortcut, or a hint elsewhere.
bind() {
  if command -v gsettings >/dev/null && gsettings list-schemas | grep -qx org.gnome.settings-daemon.plugins.media-keys; then
    local schema=org.gnome.settings-daemon.plugins.media-keys
    local path="/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/$1/"
    local list; list="$(gsettings get $schema custom-keybindings)"
    case "$list" in
      *"$path"*) ;;
      "@as []"|"[]") gsettings set $schema custom-keybindings "['$path']" ;;
      *) gsettings set $schema custom-keybindings "${list%]}, '$path']" ;;
    esac
    gsettings set "$schema.custom-keybinding:$path" name "$2"
    gsettings set "$schema.custom-keybinding:$path" command "$3"
    gsettings set "$schema.custom-keybinding:$path" binding "$4"
    return 0
  fi
  warn "No GNOME here. Bind this command to a key in your desktop's settings: $3"
  return 1
}
if [ -n "$shortcut" ] && bind the-gate 'The Gate: listen' "$bin/the-gate listen" "$shortcut"; then
  say "Press $shortcut to talk. Press it again to stop early."
fi
if [ -n "$silent_shortcut" ] && bind the-gate-silent 'The Gate: silent mode' "$bin/the-gate silent" "$silent_shortcut"; then
  say "Press $silent_shortcut to switch silent mode: no speaking and no listening."
fi

say "Installed. Open 'The Gate' from your apps, or run: the-gate"
say "Settings: $conf/config.toml"
case ":$PATH:" in *":$bin:"*) ;; *) warn "Add $bin to your PATH." ;; esac
