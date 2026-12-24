#!/usr/bin/env bash
# Runs a command on a Linux desktop of its own, as a person has one: a display with a window manager, and a session bus with
# the desktop's portal (GTK's), a notification server, a panel with a tray, a sound server whose microphone hears what it
# plays, and what a screen reader reads. What stands for each of those in the other specs is left out here
# (e2e/realDesktop.spec.ts):
#
#   ALTHAR_E2E_APP=native bash scripts/onADesktop.sh bunx playwright test e2e/realDesktop.spec.ts --trace off
#
# It needs what native-specs.yml installs for it. As root the portal may read any process, which hides what it refuses a
# person: that right is taken away.
set -euo pipefail
export ALTHAR_E2E_DESKTOP=1 XDG_CURRENT_DESKTOP=GNOME
XDG_RUNTIME_DIR="$(mktemp -d)"
# GTK's picker starts in a folder rather than on what was opened lately, where it lets no folder be chosen.
XDG_CONFIG_HOME="$XDG_RUNTIME_DIR/config"
mkdir -p "$XDG_CONFIG_HOME/glib-2.0/settings"
printf "[org/gtk/settings/file-chooser]\nstartup-mode='cwd'\n" >"$XDG_CONFIG_HOME/glib-2.0/settings/keyfile"
export XDG_RUNTIME_DIR XDG_CONFIG_HOME GSETTINGS_BACKEND=keyfile
as=()
if [ "$(id -u)" = 0 ]; then as=(setpriv --bounding-set=-sys_ptrace --inh-caps=-sys_ptrace); fi
# shellcheck disable=SC2016
exec ${as[@]+"${as[@]}"} xvfb-run -a -s "-screen 0 1600x1000x24 -noreset" dbus-run-session -- bash -c '
  dbus-update-activation-environment DISPLAY XAUTHORITY XDG_CURRENT_DESKTOP XDG_RUNTIME_DIR XDG_CONFIG_HOME GSETTINGS_BACKEND
  # What the system itself says of sleep, and what the session holds awake by: stand-ins over buses of their own, as nothing
  # here may put this computer to sleep.
  DBUS_SYSTEM_BUS_ADDRESS="$(dbus-daemon --session --fork --print-address)"
  export DBUS_SYSTEM_BUS_ADDRESS
  python="${ALTHAR_E2E_PYTHON:-/usr/bin/python3}"
  "$python" -m dbusmock --system --template logind >/dev/null &
  "$python" -m dbusmock --session org.gnome.SessionManager /org/gnome/SessionManager org.gnome.SessionManager >/dev/null &
  openbox & dunst & xfce4-panel & pulseaudio --daemonize=no --exit-idle-time=-1 -n -L "module-native-protocol-unix" -L "module-null-sink sink_name=room" -L "module-remap-source master=room.monitor source_name=microphone" &
  "$@" && code=0 || code=$?
  kill $(jobs -p) 2>/dev/null
  exit "$code"' desktop "$@"
