#!/usr/bin/env bash
# Runs a command where it may change this Linux computer's own settings with nothing outside hearing of it: in mounts of its
# own, `/etc` a copy, and a display and a session bus of its own. As root, as a container is:
#
#   ALTHAR_E2E_APP=native bash scripts/inARoom.sh bunx playwright test e2e/thisComputer.spec.ts --trace off
set -euo pipefail
export ALTHAR_E2E_THIS_COMPUTER=1
room="$(mktemp -d)"
# shellcheck disable=SC2016
unshare --mount bash -c '
  mount -t tmpfs tmpfs "$1"
  cp -a /etc "$1/etc"
  mount --bind "$1/etc" /etc
  shift
  exec xvfb-run -a -s "-screen 0 1600x1000x24 -noreset" dbus-run-session -- "$@"' room "$room" "$@" && code=0 || code=$?
rmdir "$room"
exit "$code"
