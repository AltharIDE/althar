import { execFileSync, spawn, type StdioOptions } from 'node:child_process'
import { join } from 'node:path'

import { assert, beforeAll } from '@effect/vitest'

import { folder } from './folders'

/*
 * Both programs a person runs as `althar`, apps/cli's and the one in Rust (crates/cli), built and run alike. Either takes the
 * fake agents where a test says; ALTHAR_COMMAND_LINE names the Rust one built already, with its `testing` feature.
 */

const root = join(import.meta.dirname, '../../..')
export const windows = process.platform === 'win32'
const CLI = join(root, 'apps/cli')
const CONFORMANCE = join(root, 'packages/runtime-conformance')
const rust = process.env.ALTHAR_COMMAND_LINE ?? join(root, 'target/debug', windows ? 'althar.exe' : 'althar')
const programs = {
  TypeScript: [process.execPath, join(CLI, 'dist/faked/althar.js')],
  Rust: [rust],
} as const
export type Name = keyof typeof programs

/** Builds both first, in the file that runs them. */
export const builds = () =>
  beforeAll(() => {
    const stdio: StdioOptions = ['ignore', 'ignore', 'inherit']
    const vp = join(CLI, 'node_modules/vite-plus/bin/vp')
    execFileSync(process.execPath, [vp, 'build', '--config', join(import.meta.dirname, 'commandLine.vite.config.ts'), CLI], {
      cwd: CLI,
      stdio,
    })
    execFileSync(process.execPath, [vp, 'build', '--config', 'vite.agent.config.ts'], { cwd: CONFORMANCE, stdio })
    if (process.env.ALTHAR_COMMAND_LINE === undefined)
      execFileSync('cargo', ['build', '--locked', '-p', 'althar-cli', '--features', 'althar-cli/testing'], { cwd: root, stdio })
  })

export interface Ended {
  readonly code: number | string | null
  readonly out: string
  readonly err: string
}

/** What is done once the program has written `after`: words typed, the input ended, or a signal sent. */
export type Act = { readonly after: string | RegExp } & (
  | { readonly types: string }
  | { readonly ends: true }
  | { readonly signal: NodeJS.Signals }
  | { readonly does: () => Promise<void> }
)

/** The fake agents in place of this computer's, in a task of the command line's own. */
export const FAKED = { ALTHAR_FAKE_AGENTS: '1', ALTHAR_FAKE_AGENT: join(CONFORMANCE, 'dist/fakeAgent.js') }

const WITHIN = 60_000

export const runs = (
  name: Name,
  args: ReadonlyArray<string>,
  acts: ReadonlyArray<Act> = [],
  env: Readonly<Record<string, string>> = {},
): Promise<Ended> =>
  new Promise((done, failed) => {
    const home = folder('cli-home')
    const [command, ...before] = programs[name]
    const child = spawn(command, [...before, ...args], {
      stdio: 'pipe',
      env: {
        HOME: home,
        USERPROFILE: home,
        PATH: process.env.PATH,
        ...env,
        ...(process.env.SystemRoot === undefined ? {} : { SystemRoot: process.env.SystemRoot }),
      },
    })
    let [out, err] = ['', '']
    const left = [...acts]
    // Each waits for what is written past where the one before found its own.
    let [from, doing] = [0, false]
    const late = setTimeout(() => {
      child.kill('SIGKILL')
      failed(new Error(`${name}: ${args.join(' ')} waits for ${String(left[0]?.after)}, having said:\n${out}\n${err}`))
    }, WITHIN)
    const goOn = () => {
      for (let next = left[0]; next !== undefined && !doing; next = left[0]) {
        const rest = out.slice(from)
        const at = typeof next.after === 'string' ? rest.indexOf(next.after) : rest.search(next.after)
        if (at === -1) return
        from += at + (typeof next.after === 'string' ? next.after.length : 1)
        left.shift()
        if ('types' in next) child.stdin.write(next.types)
        else if ('ends' in next) child.stdin.end()
        else if ('signal' in next) child.kill(next.signal)
        else {
          // What is left waits for it.
          doing = true
          void next.does().then(() => {
            doing = false
            goOn()
          }, failed)
        }
      }
    }
    child.stdin.on('error', () => undefined)
    child.stdout.on('data', (data: Buffer) => {
      out += data.toString()
      goOn()
    })
    child.stderr.on('data', (data: Buffer) => void (err += data.toString()))
    child.once('error', failed)
    child.once('close', (code, signal) => {
      clearTimeout(late)
      done({ code: code ?? signal, out, err })
    })
    goOn()
  })

/** What a program ended as, but for the ids made as it ran. */
export const told = ({ code, out, err }: Ended): Ended => {
  const named = (text: string) => text.replaceAll(/\b(cmd|thr)_[0-9a-f]{32}\b/g, '$1_*')
  return { code, out: named(out), err: named(err) }
}

export const both = async (args: ReadonlyArray<string>, acts: ReadonlyArray<Act> = [], env: Readonly<Record<string, string>> = {}) => {
  const [typescript, inRust] = [await runs('TypeScript', args, acts, env), await runs('Rust', args, acts, env)]
  assert.deepStrictEqual(told(inRust), told(typescript), args.join(' '))
  return inRust
}
