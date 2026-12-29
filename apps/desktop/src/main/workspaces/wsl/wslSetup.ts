import { wslCommandArguments, wslFailure, type TransportError, type WslTarget } from '@althar/transport-node'

import script from '../../../../../host/bootstrap/ssh.sh?raw'
import rootScript from '../../../../../host/bootstrap/wsl.sh?raw'

/*
 * Setting a workspace up in a WSL distro, as setup.ts runs it beside a server's: the same bootstrap protocol (ssh.sh),
 * run as the distro's user through wsl.exe rather than OpenSSH, after wsl.sh, as root, has systemd running and the
 * user's manager lingering (apps/host/bootstrap/README.md, "In a WSL distro"). WSL is the way in: no host key, no login
 * key, and root needs no password, so what a server's administrator does by hand Althar does here, saying each step.
 */

const quote = (value: string) => `'${value.replaceAll("'", "'\\''")}'`

/**
 * What wsl.exe's own environment lacks for the distro user's systemd: where its manager listens. WSLg points
 * XDG_RUNTIME_DIR at a folder of its own, where `systemctl --user` finds nothing.
 */
const MANAGER = [
  'export XDG_RUNTIME_DIR="/run/user/$(id -u)"',
  'if [ -S "$XDG_RUNTIME_DIR/bus" ]; then export DBUS_SESSION_BUS_ADDRESS="unix:path=$XDG_RUNTIME_DIR/bus"; fi',
].join('\n')

/**
 * A script piped to the distro's sh with its operation and arguments set before it, rather than on wsl.exe's command
 * line, which Windows caps at 32,767 characters and a release's signed manifest goes past.
 */
const piped = (body: string, operation: string, args: ReadonlyArray<string>) =>
  `set -- ${[operation, ...args].map(quote).join(' ')}\n${body}`

/** ssh.sh's operation, as the workspace's user: wsl.exe's arguments, and its stdin. */
export const wslBootstrap = (target: WslTarget, operation: string, args: ReadonlyArray<string>) => ({
  args: wslCommandArguments(target, ['/bin/sh', '-s']),
  input: `${MANAGER}\n${piped(script, operation, args)}`,
})

/** wsl.sh's operation, as root. */
export const wslRoot = (target: WslTarget, operation: string, args: ReadonlyArray<string> = []) => ({
  args: wslCommandArguments(target, ['/bin/sh', '-s'], true),
  input: piped(rootScript, operation, args),
})

/** Who the distro runs a command as, by default or as the target names: its login and uid, a line each. */
export const wslLogin = (target: WslTarget) => wslCommandArguments(target, ['/bin/sh', '-c', 'id -un && id -u'])

/** The archive fetched and checked on this PC, copied into the distro where ssh.sh's upload waits for it, through /mnt. */
export const wslCopyIn = (target: WslTarget, file: string, to: string) =>
  wslCommandArguments(target, ['/bin/sh', '-c', 'cp -- "$(wslpath -u "$1")" "$2"', 'sh', file, to])

/**
 * A distro's /etc/wsl.conf with systemd on: `systemd=true` in its [boot] section, in place of any systemd line there,
 * the section added where it has none. Everything else stays as it was, line for line.
 */
export const withSystemd = (conf: string) => {
  const lines = conf.split(/\r?\n/)
  if (lines.at(-1) === '') lines.pop()
  const out: string[] = []
  let inBoot = false
  let done = false
  for (const line of lines) {
    if (/^\s*\[.*\]\s*$/.test(line)) {
      if (inBoot && !done) {
        out.push('systemd=true')
        done = true
      }
      inBoot = /^\s*\[boot\]\s*$/i.test(line)
      out.push(line)
      continue
    }
    if (inBoot && /^\s*systemd\s*=/i.test(line)) {
      if (!done) out.push('systemd=true')
      done = true
      continue
    }
    out.push(line)
  }
  if (inBoot && !done) out.push('systemd=true')
  else if (!done) out.push(...(out.length > 0 && out.at(-1)?.trim() !== '' ? [''] : []), '[boot]', 'systemd=true')
  return `${out.join('\n')}\n`
}

/** The transport's codes for WSL's own troubles, which the setup says as they are. */
const IN_WSL: Partial<Record<TransportError['reason'], string>> = {
  WslDistroMissing: 'WslDistroMissing',
  WslNotInstalled: 'WslNotInstalled',
  WslWontStart: 'WslWontStart',
}

/**
 * What stopped a run of wsl.exe that never reached the distro's sh, by WSL's own codes: the distro gone, WSL not there or
 * not turned on, or the distro not starting. Undefined where it says nothing WSL's.
 */
export const wslTroubleOf = (stderr: string, stdout: string): string | undefined =>
  IN_WSL[wslFailure(`${stderr}\n${stdout}`.replaceAll('\0', '')).reason]
