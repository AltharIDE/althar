#!/bin/sh
# Run by the desktop as root in a WSL distro on the same PC, piped to `wsl.exe --user root --exec /bin/sh -s -- <operation>`,
# before ssh.sh sets a workspace up there as the distro's user (README.md, "In a WSL distro").
set -eu
umask 022
export LC_ALL=C
PATH=/usr/local/bin:/usr/bin:/bin:/usr/local/sbin:/usr/sbin:/sbin
export PATH

event() { printf '%s\n' "{\"protocol\":1,\"step\":\"$1\",\"state\":\"$2\"${3:-}}"; }
fail() { event "$1" failed ",\"code\":\"$2\""; exit 1; }

[ "$(id -u)" = 0 ] || fail look InvalidLogin
operation=${1:-}
if [ "$#" -gt 0 ]; then shift; fi

# The workspace's own user where the distro's default is root, as ssh.sh's root-login makes it for a server: althar, made
# once and known by the id kept for it, so an althar of the person's own is never taken over.
account() {
  state=/var/lib/althar-host-bootstrap
  [ ! -L "$state" ] && mkdir -p -m 700 -- "$state" || fail setup UnsafeState
  marker=$state/account
  if getent passwd althar >/dev/null; then
    [ -f "$marker" ] && [ "$(cat -- "$marker")" = "$(id -u althar)" ] || fail setup AccountConflict
  else
    [ ! -f "$marker" ] || [ "$(cat -- "$marker")" = pending ] || fail setup AccountConflict
    printf '%s\n' pending > "$marker"
    useradd --create-home --shell /bin/sh -- althar || fail setup AccountCreationFailed
    id -u althar > "$marker"
  fi
  event setup done ',"login":"althar"'
}

case "$operation" in
  prepare)
    # prepare <login>: systemd running, and lingering on for the login (althar, made, where it's root), so its user
    # manager starts with the distro and the workspace runs while the distro does, whoever is logged in.
    [ "$#" -eq 1 ] || fail look InvalidRequest
    login=$1
    if [ ! -d /run/systemd/system ]; then
      # Turned on, but the distro hasn't started again since.
      if grep -Eqs '^[[:space:]]*systemd[[:space:]]*=[[:space:]]*true' /etc/wsl.conf; then fail look SystemdPending; fi
      fail look NoSystemd
    fi
    if [ "$login" = root ]; then
      account
      login=althar
    fi
    case "$login" in ''|*[!a-zA-Z0-9_.-]*) fail look InvalidLogin ;; esac
    uid=$(id -u -- "$login") || fail look InvalidLogin
    [ "$uid" != 0 ] || fail setup DedicatedUserRequired
    loginctl enable-linger -- "$login" || fail setup AccountLingerFailed
    tries=0
    until [ -d "/run/user/$uid/systemd" ]; do
      tries=$((tries + 1))
      [ "$tries" -lt 80 ] || fail look NoUserManager
      sleep 0.25
    done
    event look done ",\"login\":\"$login\",\"linger\":true"
    ;;
  systemd)
    # systemd <wsl.conf as base64>: the distro's /etc/wsl.conf as the desktop wrote it (the one there, with [boot]
    # systemd=true), whole; WSL reads it as the distro starts again.
    [ "$#" -eq 1 ] && [ "${#1}" -le 87400 ] || fail setup InvalidRequest
    case "$1" in *[!A-Za-z0-9+/=]*) fail setup InvalidRequest ;; esac
    [ ! -L /etc/wsl.conf ] || fail setup UnsafeState
    printf '%s' "$1" | base64 -d > /etc/wsl.conf.althar || fail setup InvalidRequest
    chmod 644 /etc/wsl.conf.althar
    mv -f -- /etc/wsl.conf.althar /etc/wsl.conf
    event setup done ',"systemd":true'
    ;;
  wsl-conf)
    if [ -f /etc/wsl.conf ]; then cat -- /etc/wsl.conf; fi
    ;;
  *) fail look InvalidRequest ;;
esac
