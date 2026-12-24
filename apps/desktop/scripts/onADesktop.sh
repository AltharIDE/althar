#!/usr/bin/env bash
# Runs a command on a Linux desktop of its own, as a person has one: a display with a window manager, and a session bus with
# the desktop's portal (GTK's), a notification server, a panel with a tray, a sound server whose microphone hears what it
# plays, and what a screen reader reads. What stands for each of those in the other specs is left out here
# (e2e/realDesktop.spec.ts):
#
#   ALTHAR_E2E_APP=native bash scripts/onADesktop.sh bunx playwright test e2e/realDesktop.spec.ts --trace off
#
# It is on X, with Openbox and Xfce's panel; with ALTHAR_E2E_DESKTOP=wayland, on Wayland alone, with Sway and its bar.
#
# It needs what native-specs.yml installs for it. As root the portal may read any process, which hides what it refuses a
# person: that right is taken away.
set -euo pipefail

if [ "${1:-}" != --within ]; then
  export ALTHAR_E2E_DESKTOP="${ALTHAR_E2E_DESKTOP:-x11}" XDG_CURRENT_DESKTOP=GNOME
  XDG_RUNTIME_DIR="$(mktemp -d)"
  # GTK's picker starts in a folder rather than on what was opened lately, where it lets no folder be chosen.
  XDG_CONFIG_HOME="$XDG_RUNTIME_DIR/config"
  mkdir -p "$XDG_CONFIG_HOME/glib-2.0/settings"
  printf "[org/gtk/settings/file-chooser]\nstartup-mode='cwd'\n" >"$XDG_CONFIG_HOME/glib-2.0/settings/keyfile"
  export XDG_RUNTIME_DIR XDG_CONFIG_HOME GSETTINGS_BACKEND=keyfile
  on=()
  if [ "$(id -u)" = 0 ]; then on+=(setpriv --bounding-set=-sys_ptrace --inh-caps=-sys_ptrace); fi
  if [ "$ALTHAR_E2E_DESKTOP" = wayland ]; then unset DISPLAY; else on+=(xvfb-run -a -s "-screen 0 1600x1000x24 -noreset"); fi
  exec ${on[@]+"${on[@]}"} dbus-run-session -- bash "$0" --within "$@"
fi
shift
python="${ALTHAR_E2E_PYTHON:-/usr/bin/python3}"

if [ "$ALTHAR_E2E_DESKTOP" = wayland ]; then
  export WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman
  # A window asked for by a press comes to the front, as GNOME and KDE have it; Sway only marks it by itself.
  cat >"$XDG_RUNTIME_DIR/sway" <<'EOF'
output HEADLESS-1 resolution 1600x1000
xwayland disable
default_border none
default_floating_border none
for_window [app_id=".*"] floating enable
focus_on_window_activation focus
bar {
  position bottom
}
EOF
  sway -c "$XDG_RUNTIME_DIR/sway" >"$XDG_RUNTIME_DIR/sway.log" 2>&1 &
  for _ in $(seq 60); do
    SWAYSOCK="$(find "$XDG_RUNTIME_DIR" -name 'sway-ipc.*' | head -1)"
    if [ -n "$SWAYSOCK" ] && swaymsg -s "$SWAYSOCK" -t get_version >/dev/null 2>&1; then break; fi
    sleep 0.25
  done
  WAYLAND_DISPLAY="$(basename "$(find "$XDG_RUNTIME_DIR" -name 'wayland-?' | head -1)")"
  export SWAYSOCK WAYLAND_DISPLAY
  dbus-update-activation-environment WAYLAND_DISPLAY
  mako &
  # Its pointer and its keyboard, there throughout as a computer's are.
  "$python" "$(dirname "$0")/../e2e/driver/seat.py" serve >/dev/null &
else
  dbus-update-activation-environment DISPLAY XAUTHORITY
  openbox &
  dunst &
  xfce4-panel &
fi
dbus-update-activation-environment XDG_CURRENT_DESKTOP XDG_RUNTIME_DIR XDG_CONFIG_HOME GSETTINGS_BACKEND
pulseaudio --daemonize=no --exit-idle-time=-1 -n -L module-native-protocol-unix -L "module-null-sink sink_name=room" \
  -L "module-remap-source master=room.monitor source_name=microphone" &

# What the system itself says of sleep, and what the session holds awake by: stand-ins over buses of their own, as nothing
# here may put this computer to sleep.
DBUS_SYSTEM_BUS_ADDRESS="$(dbus-daemon --session --fork --print-address)"
export DBUS_SYSTEM_BUS_ADDRESS
"$python" -m dbusmock --system --template logind >/dev/null &
"$python" -m dbusmock --session org.gnome.SessionManager /org/gnome/SessionManager org.gnome.SessionManager >/dev/null &

"$@" && code=0 || code=$?
# shellcheck disable=SC2046
kill $(jobs -p) 2>/dev/null || true
exit "$code"
