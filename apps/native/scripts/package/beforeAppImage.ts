import { OLDEST_GLIBC } from './needs.ts'

/*
 * What an AppImage asks of the computer before it starts Althar, sourced by its AppRun from resources/before.sh
 * (patches/app-builder-lib@….patch). Where the system's loader refuses a program, for a C library older than the feed promises
 * or a library that isn't there, it says so in a terminal alone, and an app opened from a file manager ends without a word. A deb
 * and an rpm name what they need to their system, which sees to it.
 *
 * AppRun gives it BIN, the program, and `error`, which shows a box by zenity or kdialog, or prints, and exits.
 */

const RELEASES = 'https://github.com/AltharIDE/althar/releases'

/** The script, naming the last Electron version, which opens on older Linuxes, where it is known. */
export const beforeAppImage = (lastElectron?: string): string => {
  const earlier =
    lastElectron === undefined
      ? `An earlier version may still open here: ${RELEASES}`
      : `Althar ${lastElectron} may still open here: ${RELEASES}/tag/v${lastElectron}`
  return `# Written by apps/native/scripts/package/beforeAppImage.ts.
cannot_open() {
  # AppRun starts the app as it exits, unless this says not to.
  isEulaAccepted=0
  printf '%s\\n' "$1" >&2
  error "$1" > /dev/null
}
loaded="$(LC_ALL=C LD_TRACE_LOADED_OBJECTS=1 "$BIN" 2>&1 || true)"
case "$loaded" in
  # Not its "weak version", which a program does without.
  *": version \\\`GLIBC_"*"not found"*|*"required file not found"*)
    cannot_open "Althar can't open on this Linux: it needs glibc ${OLDEST_GLIBC} or later, as Ubuntu 22.04, Debian 12, Fedora 35 and RHEL 9 have. ${earlier}" ;;
  *"=> not found"*)
    cannot_open "Althar can't open: this computer is missing $(printf '%s\\n' "$loaded" | awk '/=> not found/ { printf "%s%s", said++ ? ", " : "", $1 }'). Install what has it, then open Althar again." ;;
esac
`
}
