import { execFileSync } from 'node:child_process'
import { cpSync, existsSync, mkdirSync, readdirSync, realpathSync, rmSync } from 'node:fs'
import { join } from 'node:path'

import { signApp, signer } from './mac.ts'
import { RUNTIME_PROGRAM } from './program.ts'
import { desktop } from './stage.ts'

/*
 * The app out of a package that carries the runtime in Rust alone (runtimes.ts), and the very same app on the TypeScript's: a copy
 * with the bundle in the Rust's place, which it then runs on the Node it has. What times the two (launchTimes.ts) and what
 * rehearses the switch (apps/runtime/compare/rehearsal.test.ts) go by it, so neither takes packages of its own.
 */

const mac = process.platform === 'darwin'
const windows = process.platform === 'win32'

/** A package in `packages` by how its name ends. */
export const packageIn = (packages: string, end: string) => {
  const name = readdirSync(packages).find((one) => one.endsWith(end))
  if (name === undefined) throw new Error(`No ${end} in ${packages}`)
  return join(packages, name)
}

/** What a folder of the app is called: a Mac's is its bundle. */
export const appNamed = (name: string) => `${name}${mac ? '.app' : ''}`
export const programOf = (app: string) => join(app, ...(mac ? ['Contents', 'MacOS', 'Althar'] : [windows ? 'Althar.exe' : 'althar']))
export const resourcesOf = (app: string) => join(app, ...(mac ? ['Contents', 'Resources'] : ['resources']))

/** Where Windows' installer puts it. */
export const INSTALLED = join(process.env.LOCALAPPDATA ?? '', 'Programs', 'althar')

/** Copies the app whole: a Mac's with all its bundle has on it. */
export const copied = (from: string, to: string) => {
  if (mac) execFileSync('ditto', [from, to])
  else cpSync(from, to, { recursive: true })
}

/** Puts the app at `to`, out of its package, by way of `scratch`. */
export const unpacked = (packages: string, to: string, scratch: string) => {
  mkdirSync(scratch, { recursive: true })
  if (windows) {
    execFileSync(packageIn(packages, '-setup.exe'), ['/S'], { stdio: 'inherit' })
    copied(INSTALLED, to)
  } else if (mac) {
    const volume = join(scratch, 'volume')
    execFileSync('hdiutil', ['attach', '-nobrowse', '-readonly', '-mountpoint', volume, packageIn(packages, `${process.arch}.dmg`)], {
      stdio: 'inherit',
    })
    copied(join(volume, 'Althar.app'), to)
    execFileSync('hdiutil', ['detach', volume], { stdio: 'inherit' })
  } else {
    execFileSync('dpkg-deb', ['-x', packageIn(packages, '.deb'), join(scratch, 'deb')])
    copied(join(scratch, 'deb', 'opt', 'Althar'), to)
  }
  if (!existsSync(join(resourcesOf(to), 'runtime', RUNTIME_PROGRAM))) throw new Error('The packages carry no runtime in Rust')
}

/** Puts the bundle, as the desktop's `dist` has it built for a package, and what it alone loads, where the app has the Rust. */
export const onNode = (app: string) => {
  const resources = resourcesOf(app)
  rmSync(join(resources, 'runtime', RUNTIME_PROGRAM))
  for (const name of ['runtime', 'assets'])
    cpSync(join(desktop, 'dist', name), join(resources, name), { recursive: true, filter: (path) => !path.endsWith('.map') })
  const pty = join('node_modules', 'node-pty')
  cpSync(realpathSync(join(desktop, pty)), join(resources, pty), { recursive: true, dereference: true })
  if (mac) signApp(app, signer(), process.arch)
}
