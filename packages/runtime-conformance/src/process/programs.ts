import { execFileSync } from 'node:child_process'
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

/** Where the adapters' packages are found from, for a runtime that isn't among them: as the desktop's bundle finds them. */
export const PACKAGES = DESKTOP

const BUNDLE = join(DESKTOP, 'dist/runtime/runtime.js')

const onNode = (name: string, bundle: string): Program => ({ name, command: process.execPath, args: ['--use-system-ca', bundle] })

/** The TypeScript runtime, as the desktop builds it. */
export const typescript = (): Program => onNode('TypeScript', BUNDLE)

/** Another runtime, by its path: a program, or a bundle Node runs. */
export const programAt = (path: string): Program =>
  /\.[cm]?js$/.test(path) ? onNode(path, resolve(path)) : { name: path, command: resolve(path), args: [] }

const namedBy = (variable: string) => {
  const path = process.env[variable]
  return path ? programAt(path) : typescript()
}

/** The runtime a scenario's other is held to: the program `ALTHAR_RUNTIME_REFERENCE` names, else the TypeScript one. */
export const reference = () => namedBy('ALTHAR_RUNTIME_REFERENCE')

/** The runtime under test: the program `ALTHAR_RUNTIME_PROGRAM` names, else the TypeScript one, held to itself. */
export const underTest = () => namedBy('ALTHAR_RUNTIME_PROGRAM')

const build = (folder: string, config: string) =>
  execFileSync(process.execPath, [join(HERE, 'node_modules/vite-plus/bin/vp'), 'build', '--config', config], {
    cwd: folder,
    stdio: ['ignore', 'ignore', 'inherit'],
  })

/** Builds what the runs start, from the sources as they are now: a second or two each. */
export const buildPrograms = () => {
  build(HERE, 'vite.agent.config.ts')
  // Whichever two are compared: the TypeScript one makes the seeds too.
  build(DESKTOP, 'vite.node.config.ts')
}
