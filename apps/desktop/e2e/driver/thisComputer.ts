import { execFileSync } from 'node:child_process'

/*
 * What is changed of the computer itself while an app runs on it, as its person would in its settings. For a computer that is
 * thrown away after, as CI's are (ALTHAR_E2E_THIS_COMPUTER=1), or a room of its own on this one (scripts/inARoom.sh).
 */

/** Whether the computer may be changed under the apps. */
export const mayChange = () => process.env.ALTHAR_E2E_THIS_COMPUTER === '1'

const asRoot = (...words: ReadonlyArray<string>) => {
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
export const proxyDesktop: Readonly<Record<string, string>> =
  // GNOME's settings, in a file of the app's own home rather than the person's: no service writes it, which would have another home.
  process.platform === 'linux' ? { XDG_CURRENT_DESKTOP: 'GNOME', GSETTINGS_BACKEND: 'keyfile' } : {}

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
  const { XDG_CONFIG_HOME: _, ...rest } = process.env
  const set = (schema: string, key: string, value: string) =>
    execFileSync('gsettings', ['set', schema, key, value], { env: { ...rest, HOME: home, ...proxyDesktop } })
  if (port !== null)
    for (const scheme of ['http', 'https']) {
      set(`org.gnome.system.proxy.${scheme}`, 'host', '127.0.0.1')
      set(`org.gnome.system.proxy.${scheme}`, 'port', String(port))
    }
  set('org.gnome.system.proxy', 'mode', port === null ? 'none' : 'manual')
}
