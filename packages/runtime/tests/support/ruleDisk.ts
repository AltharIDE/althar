import fs from 'node:fs'
import { syncBuiltinESMExports } from 'node:module'
import { posix, win32 } from 'node:path'

/*
 * A disk that isn't there, for the rules' corpus: its folders and files by path, and its links by where they lead. The
 * Rust is given the same one (apps/runtime/crates/rules/tests/corpus.rs), and reads a path on it the same way.
 */

export interface Disk {
  readonly folders: ReadonlyArray<string>
  readonly files: Readonly<Record<string, string>>
  readonly links: Readonly<Record<string, string>>
}

export const DISK: Disk = {
  folders: [
    ['/', '/etc', '/tmp', '/tmp/scratch', '/var', '/dev', '/home', '/home/ada', '/home/ada/.ssh', '/home/ada/.aws', '/home/ada/notes'],
    ['/work', '/work/app', '/work/app/.git', '/work/app/.git/logs', '/work/app/.git/logs/refs', '/work/app/src', '/work/app/sub'],
    ['/work/app/sub/deep', '/work/app/sub dir', '/work/app/node_modules', '/work/other', '/work/other/.git', '/work/other/x'],
    ['/work/.althar', '/work/.althar/canvases', '/repo', '/repo/packages', '/repo/packages/runtime'],
    ['C:\\', 'C:\\work', 'C:\\work\\app', 'C:\\work\\app\\src', 'C:\\work\\app\\.git', 'C:\\work\\other', 'C:\\work\\other\\.git'],
    ['C:\\Users', 'C:\\Users\\ada', 'C:\\Users\\ada\\.ssh', 'C:\\Temp'],
  ].flat(),
  files: {
    '/etc/passwd': '',
    '/dev/null': '',
    '/home/ada/.ssh/id_rsa': '',
    '/home/ada/.aws/credentials': '',
    '/home/ada/.npmrc': '',
    '/work/app/src/a.ts': '',
    '/work/app/src/b.ts': '',
    '/work/app/.env': '',
    '/work/app/.git/config': '',
    '/work/app/.git/logs/refs/stash':
      'a b Ada <ada@example.com> 1 +0000\tWIP on main: x\nb c Ada <ada@example.com> 2 +0000\tOn althar/retry: wip\n',
    '/work/notes.md': '',
    '/work/other/file.txt': '',
    'C:\\work\\app\\src\\a.ts': '',
    'C:\\Users\\ada\\.ssh\\id_rsa': '',
  },
  links: {
    '/work/app/creds': '/home/ada/.aws',
    '/work/app/outside': '/home/ada',
    '/work/app/link': '/work/app/src',
    '/work/app/linked': '/work/other/file.txt',
  },
}
const CWD = '/repo/packages/runtime'

/** The disk being asked. */
let disk = DISK

const missing = (path: string) => Object.assign(new Error(`ENOENT: ${path}`), { code: 'ENOENT' })

/** Where a path is on the disk, its links followed: a link leads to no other. */
const real = (asked: string): string => {
  const path = /^[A-Z]:/.test(asked) ? asked : posix.resolve(CWD, asked)
  const link = Object.keys(disk.links).find((from) => path === from || path.startsWith(`${from}/`))
  const found = link === undefined ? path : posix.join(disk.links[link]!, path.slice(link.length))
  if (!disk.folders.includes(found) && !Object.hasOwn(disk.files, found)) throw missing(asked)
  return found
}
const isThere = (path: string) => {
  try {
    return real(path) !== ''
  } catch {
    return false
  }
}
const namesIn = (path: string) => {
  const folder = real(path)
  if (!disk.folders.includes(folder)) throw missing(path)
  return [...disk.folders, ...Object.keys(disk.files), ...Object.keys(disk.links)].flatMap((each) => {
    const paths = /^[A-Z]:/.test(each) ? win32 : posix
    return each !== folder && paths.dirname(each) === folder ? [paths.basename(each)] : []
  })
}
const textOf = (path: string) => {
  const text = disk.files[real(path)]
  if (text === undefined) throw missing(path)
  return text
}

/** Runs `ask` with this disk, or one given, in place of the computer's, and its home, its temp folder and the folder it works in. */
export const onDisk = <T>(ask: () => T, given: Disk = DISK): T => {
  const own = fs as unknown as Record<string, unknown>
  const computers = Object.fromEntries(
    ['realpathSync', 'existsSync', 'statSync', 'readdirSync', 'readFileSync'].map((name) => [name, own[name]]),
  )
  const { HOME, TMPDIR } = process.env
  const running = process as unknown as Record<string, unknown>
  const cwd = running.cwd
  Object.assign(own, {
    realpathSync: real,
    existsSync: isThere,
    statSync: (path: string) => {
      const folder = disk.folders.includes(real(path))
      return { isDirectory: () => folder, isFile: () => !folder }
    },
    readdirSync: (path: string, options?: unknown) => {
      const names = namesIn(path)
      if (options === undefined) return names
      return names.map((name) => {
        const folder = disk.folders.includes(posix.join(real(path), name))
        return { name, isDirectory: () => folder, isFile: () => !folder, isSymbolicLink: () => false }
      })
    },
    readFileSync: textOf,
  })
  syncBuiltinESMExports()
  Object.assign(process.env, { HOME: '/home/ada', TMPDIR: '/tmp' })
  running.cwd = () => CWD
  disk = given
  try {
    return ask()
  } finally {
    disk = DISK
    Object.assign(own, computers)
    syncBuiltinESMExports()
    running.cwd = cwd
    for (const [name, value] of Object.entries({ HOME, TMPDIR })) {
      if (value === undefined) delete process.env[name]
      else process.env[name] = value
    }
  }
}
