import { execFileSync } from 'node:child_process'
import { existsSync, statSync } from 'node:fs'
import { join, resolve } from 'node:path'

/*
 * The runtimes there are to run: the TypeScript one, the desktop's bundle on Node, started as the native app starts it
 * (apps/native/crates/shell/src/runtime/launch.rs), and any other program that speaks the same channel, by its path. And
 * the fake agent's own program, which either of them starts.
 */

const ROOT = resolve(import.meta.dirname, '../../../..')
const DESKTOP = join(ROOT, 'apps/desktop')
const HERE = resolve(import.meta.dirname, '../..')

/** A runtime to start: what is run, before its environment. */
export interface Program {
  readonly name: string
  readonly command: string
  readonly args: ReadonlyArray<string>
}

/** The fake agent as a program of Node's (provider-adapters' fakeAgentMain.ts). */
export const FAKE_AGENT = join(HERE, 'dist/fakeAgent.js')

/** The TypeScript runtime: the bundle `ALTHAR_RUNTIME` names, as the native shell reads it, else the desktop's build. */
export const typescript = (): Program => ({
  name: 'TypeScript',
  command: process.execPath,
  args: ['--use-system-ca', process.env.ALTHAR_RUNTIME || join(DESKTOP, 'dist/runtime/runtime.js')],
})

/** Another runtime, by its program's path. */
export const programAt = (path: string): Program => ({ name: path, command: resolve(path), args: [] })

/** The runtime under test: the program `ALTHAR_RUNTIME_PROGRAM` names, else the TypeScript one, held to itself. */
export const underTest = (): Program =>
  process.env.ALTHAR_RUNTIME_PROGRAM ? programAt(process.env.ALTHAR_RUNTIME_PROGRAM) : typescript()

const build = (folder: string, config: string) =>
  execFileSync(process.execPath, [join(HERE, 'node_modules/vite-plus/bin/vp'), 'build', '--config', config], {
    cwd: folder,
    stdio: ['ignore', 'ignore', 'inherit'],
  })

/** Builds what the runs start, from the sources as they are now: a second or two each. */
export const buildPrograms = () => {
  build(HERE, 'vite.agent.config.ts')
  const named = process.env.ALTHAR_RUNTIME
  if (!named) return build(DESKTOP, 'vite.node.config.ts')
  if (!existsSync(named) || !statSync(named).isFile()) throw new Error(`ALTHAR_RUNTIME names no bundle: ${named}`)
}
