import { execFileSync } from 'node:child_process'
import { closeSync, mkdirSync, mkdtempSync, openSync, realpathSync, rmSync, writeFileSync, writeSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout } from 'node:timers/promises'
import { DatabaseSync } from 'node:sqlite'

/*
 * What is changed of the computer itself while an app runs on it, as its person would in its settings. For a computer that is
 * thrown away after, as CI's are (ALTHAR_E2E_THIS_COMPUTER=1), or a room of its own on this one (scripts/inARoom.sh).
 */

/** Whether the computer may be changed under the apps. */
export const mayChange = () => process.env.ALTHAR_E2E_THIS_COMPUTER === '1'

export const asRoot = (...words: ReadonlyArray<string>) => {
  const [program = '', ...given] = process.getuid?.() === 0 ? words : ['sudo', '-n', ...words]
  return execFileSync(program, given, { encoding: 'utf8' })
}

/** The zones a spec goes to, with Windows' own names for them. */
const ZONES = { 'Asia/Kathmandu': 'Nepal Standard Time', 'America/Phoenix': 'US Mountain Standard Time' } as const
export type Zone = keyof typeof ZONES

/** Puts the computer in a time zone, giving what puts it back. */
export const inZone = (zone: Zone): (() => void) => {
  if (process.platform === 'win32') {
    const was = execFileSync('tzutil', ['/g'], { encoding: 'utf8' }).trim()
    execFileSync('tzutil', ['/s', ZONES[zone]])
    return () => void execFileSync('tzutil', ['/s', was])
  }
  const at = '/etc/localtime'
  const was = execFileSync('readlink', [at], { encoding: 'utf8' }).trim()
  const zones = process.platform === 'darwin' ? '/var/db/timezone/zoneinfo' : '/usr/share/zoneinfo'
  asRoot('ln', '-sfn', `${zones}/${zone}`, at)
  return () => void asRoot('ln', '-sfn', was, at)
}

/** What an app started on `home` is told of the desktop, so it reads the proxy where `throughProxy` sets it. */
export const proxyDesktop = (home: string): Readonly<Record<string, string>> =>
  // GNOME's settings, in a file of the app's own home rather than the person's: no service writes it, which would have another home.
  process.platform === 'linux' ? { XDG_CURRENT_DESKTOP: 'GNOME', GSETTINGS_BACKEND: 'keyfile', XDG_CONFIG_HOME: join(home, '.config') } : {}

const INTERNET = 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings'

/** The network a Mac goes out by, as its settings name it: the first one listed. */
const macNetwork = () =>
  asRoot('networksetup', '-listallnetworkservices')
    .split('\n')
    .slice(1)
    .find((name) => name !== '' && !name.startsWith('*')) ?? 'Ethernet'

/** Sets the computer's proxy, for http and https, to the one on `port` here, or to none. */
export const throughProxy = (home: string, port: number | null): void => {
  if (process.platform === 'win32') {
    const set = (name: string, type: string, value: string) =>
      execFileSync('reg', ['add', INTERNET, '/v', name, '/t', type, '/d', value, '/f'], { stdio: 'ignore' })
    if (port !== null) set('ProxyServer', 'REG_SZ', `127.0.0.1:${port}`)
    set('ProxyEnable', 'REG_DWORD', port === null ? '0' : '1')
    return
  }
  if (process.platform === 'darwin') {
    const network = macNetwork()
    for (const kind of ['webproxy', 'securewebproxy']) {
      if (port === null) asRoot('networksetup', `-set${kind}state`, network, 'off')
      else asRoot('networksetup', `-set${kind}`, network, '127.0.0.1', String(port))
    }
    return
  }
  const set = (schema: string, key: string, value: string) =>
    execFileSync('gsettings', ['set', schema, key, value], { env: { ...process.env, HOME: home, ...proxyDesktop(home) } })
  if (port !== null)
    for (const scheme of ['http', 'https']) {
      set(`org.gnome.system.proxy.${scheme}`, 'host', '127.0.0.1')
      set(`org.gnome.system.proxy.${scheme}`, 'port', String(port))
    }
  set('org.gnome.system.proxy', 'mode', port === null ? 'none' : 'manual')
}

export const powershell = (script: string) =>
  execFileSync('powershell', ['-NoProfile', '-NonInteractive', '-Command', `$ErrorActionPreference = 'Stop'; ${script}`], {
    encoding: 'utf8',
  })

/** Puts the computer's apps in dark or light, as its settings do; a Linux desktop says it another way, by its portal. */
export const inTheDark = (dark: boolean): void => {
  if (process.platform === 'darwin')
    return void execFileSync('osascript', [
      '-e',
      `tell application "System Events" to tell appearance preferences to set dark mode to ${dark}`,
    ])
  // Windows' Settings writes it, then tells every window.
  powershell(`
    Set-ItemProperty 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize' AppsUseLightTheme ${dark ? 0 : 1} -Type DWord -Force
    $tells = Add-Type -PassThru -Name Tells -Namespace Althar -MemberDefinition '[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr SendMessageTimeout(IntPtr window, uint message, IntPtr w, string l, uint how, uint wait, out IntPtr said);'
    $said = [IntPtr]::Zero
    [void]$tells::SendMessageTimeout([IntPtr]0xffff, 0x1A, [IntPtr]::Zero, 'ImmersiveColorSet', 2, 2000, [ref]$said)`)
}

export type Size = readonly [width: number, height: number]

/** One every runner's display offers. */
export const SMALL_SCREEN: Size = [1024, 768]

const swift = (script: string) => execFileSync('swift', ['-'], { input: `import CoreGraphics\n${script}`, encoding: 'utf8' })

/** The size the screen is at now, on a Mac and on Windows. */
export const screenIs = (): Size => {
  const said =
    process.platform === 'darwin'
      ? swift('let now = CGDisplayCopyDisplayMode(CGMainDisplayID())!\nprint(now.width, now.height)')
      : powershell(
          "Add-Type -AssemblyName System.Windows.Forms; $now = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; '{0} {1}' -f $now.Width, $now.Height",
        )
  const [width = 0, height = 0] = said.trim().split(' ').map(Number)
  return [width, height]
}

/** Puts the screen at a size it offers, as the computer's settings do. */
export const setScreen = ([width, height]: Size): void => {
  if (process.platform !== 'darwin') return void powershell(`Set-DisplayResolution -Width ${width} -Height ${height} -Force`)
  swift(`
    let display = CGMainDisplayID()
    let modes = CGDisplayCopyAllDisplayModes(display, nil) as! [CGDisplayMode]
    let wanted = modes.first { $0.width == ${width} && $0.height == ${height} && $0.pixelWidth == $0.width }!
    var change: CGDisplayConfigRef?
    CGBeginDisplayConfiguration(&change)
    CGConfigureDisplayWithDisplayMode(change, display, wanted, nil)
    CGCompleteDisplayConfiguration(change, .forSession)`)
}

export interface SmallDisk {
  readonly at: string
  /** Leaves no room on it. */
  readonly fill: () => void
  /** Gives back the room `fill` took. */
  readonly empty: () => void
  readonly close: () => void
}

/**
 * Empties the store's log into the store, and cuts it to nothing. Else the room it has already, as long as it ever was, takes a
 * short turn whole on a disk with none left, and there is nothing to say: Althar had what it needed.
 */
export const emptyStoreLog = async (profile: string) => {
  const store = new DatabaseSync(join(profile, 'althar.sqlite'))
  try {
    // For what reads it to be done.
    store.exec('PRAGMA busy_timeout = 30000')
    // While Althar empties it itself, SQLite says so at once, however long it is told to wait.
    const until = Date.now() + 30_000
    while (store.prepare('PRAGMA wal_checkpoint(TRUNCATE)').get()?.busy !== 0) {
      if (Date.now() > until) throw new Error('The store’s log is never free to empty')
      await setTimeout(100)
    }
  } finally {
    store.close()
  }
}

/** A disk of the test's own, of so many megabytes, for filling. */
export const smallDisk = (megabytes: number): SmallDisk => {
  const beside = realpathSync(mkdtempSync(join(tmpdir(), 'althar-disk-')))
  const image = join(beside, process.platform === 'win32' ? 'disk.vhdx' : 'disk.dmg')
  const at = join(beside, 'disk')
  const diskpart = (...lines: ReadonlyArray<string>) => {
    const script = join(beside, 'disk.txt')
    writeFileSync(script, lines.join('\r\n'))
    execFileSync('diskpart', ['/s', script])
  }
  mkdirSync(at)
  if (process.platform === 'win32')
    diskpart(
      `create vdisk file="${image}" maximum=${megabytes} type=expandable`,
      'attach vdisk',
      'create partition primary',
      'format fs=ntfs quick',
      `assign mount="${at}"`,
    )
  else if (process.platform === 'darwin') {
    execFileSync('hdiutil', ['create', '-size', `${megabytes}m`, '-fs', 'APFS', '-volname', 'Kestrel', image])
    execFileSync('hdiutil', ['attach', image, '-mountpoint', at, '-nobrowse'])
  } else asRoot('mount', '-t', 'tmpfs', '-o', `size=${megabytes}m,mode=1777`, 'tmpfs', at)
  const filler = join(at, 'filler')
  return {
    at,
    fill: () => {
      mkdirSync(filler)
      const full = (write: () => void) => {
        try {
          for (;;) write()
        } catch (error) {
          if ((error as NodeJS.ErrnoException).code !== 'ENOSPC') throw error
        }
      }
      const file = openSync(join(filler, 'large'), 'a')
      try {
        // In ever smaller pieces, so nothing is left over.
        for (let piece = 1 << 24; piece >= 512; piece /= 2) full(() => writeSync(file, Buffer.alloc(piece, 1)))
      } finally {
        closeSync(file)
      }
      // And what a disk keeps for the names and the smallest files, as Windows' does.
      let made = 0
      full(() => writeFileSync(join(filler, `small-${(made += 1)}`), 'x'.repeat(400)))
    },
    empty: () => rmSync(filler, { recursive: true, force: true }),
    close: () => {
      if (process.platform === 'win32') diskpart(`select vdisk file="${image}"`, 'detach vdisk')
      else if (process.platform === 'darwin') execFileSync('hdiutil', ['detach', at, '-force'])
      else asRoot('umount', '--lazy', at)
      rmSync(beside, { recursive: true, force: true })
    },
  }
}
