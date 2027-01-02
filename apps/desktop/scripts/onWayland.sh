#!/usr/bin/env bash
# Runs a command on a Wayland session of its own, with no X display beside it: a headless sway, a session bus, and a
# keyboard, a pointer and an input method that stay plugged in (e2e/driver/seat.py):
#
#   ALTHAR_E2E_APP=native bash scripts/onWayland.sh bunx playwright test e2e/wayland.spec.ts --trace off
#
# With --fractional its screens are two, one at 1.25 and one at 1.5. It needs sway, grim, wl-clipboard, dbus and python3.
set -euo pipefail
fractional=
if [ "${1:-}" = --fractional ]; then
  fractional=1
  shift
fi
room="$(mktemp -d)"
# The desktop's portal, started on the bus by what a test asks, mounts a folder of its own there and may outlive it by a moment.
# What can't be removed is left: how the command ended is what this says.
trap 'fusermount3 -uz "$room/run/doc" 2>/dev/null || true; rm -rf "$room" 2>/dev/null || true' EXIT
mkdir -m 700 "$room/run"
if [ -n "$fractional" ]; then
  screens=2
  printf '%s\n' 'output HEADLESS-1 resolution 2560x1600 position 0 0 scale 1.25' \
    'output HEADLESS-2 resolution 1920x1200 position 2048 0 scale 1.5' >"$room/sway"
else
  screens=1
  echo 'output HEADLESS-1 resolution 1600x1000 position 0 0 scale 1' >"$room/sway"
fi
cat >>"$room/sway" <<'SWAY'
default_border none
default_floating_border none
for_window [app_id=".*"] floating enable
focus_follows_mouse no
xwayland disable
SWAY
unset DISPLAY WAYLAND_DISPLAY SWAYSOCK
export XDG_RUNTIME_DIR="$room/run" XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=sway ROOM="$room"
export WLR_BACKENDS=headless WLR_HEADLESS_OUTPUTS="$screens" WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman
# shellcheck disable=SC2016
dbus-run-session -- bash -c '
  # Waits up to ten seconds for what a glob names, and says it.
  first() { for _ in $(seq 100); do for one in $1; do if [ -S "$one" ]; then echo "$one"; return; fi; done; sleep 0.1; done; return 1; }
  sway -c "$ROOM/sway" >"$ROOM/sway.log" 2>&1 &
  sway=$!
  SWAYSOCK="$(first "$XDG_RUNTIME_DIR/sway-ipc.*.sock")" && WAYLAND_DISPLAY="$(first "$XDG_RUNTIME_DIR/wayland-*")" || { cat "$ROOM/sway.log" >&2; exit 1; }
  export SWAYSOCK WAYLAND_DISPLAY="${WAYLAND_DISPLAY##*/}"
  python3 e2e/driver/seat.py serve >"$ROOM/seat.log" 2>&1 &
  seat=$!
  first "$XDG_RUNTIME_DIR/althar-seat" >/dev/null || { cat "$ROOM/seat.log" >&2; exit 1; }
  "$@" && code=0 || code=$?
  kill "$seat" "$sway" 2>/dev/null
  wait "$sway" 2>/dev/null
  exit "$code"' wayland "$@"
