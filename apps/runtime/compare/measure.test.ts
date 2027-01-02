import { execFileSync } from 'node:child_process'
import { mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { backup, DatabaseSync } from 'node:sqlite'
import { setTimeout as sleep } from 'node:timers/promises'

import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { both, clientOver, program, started } from './compare'
import { folder } from './folders'
import { busy, quiet } from './seeds'

/*
 * How long each runtime takes from its start to ready and to its first GetHome answered, and what it holds in memory at
 * rest, on the desktop's startup profile: each as the app starts it, a process of its own on fd 3, by turns. It gates
 * nothing, and runs only where asked, with a release build and the desktop's runtime built for a package:
 *
 *   cargo build --release -p althar-runtime
 *   cd apps/desktop && bunx vp build --config vite.node.config.ts --mode package
 *   cd packages/runtime && ALTHAR_MEASURE=5 ALTHAR_RUNTIME=…/release/althar-runtime ALTHAR_NODE=…/node \
 *     bunx vp test run --config ../../apps/runtime/compare/vite.config.ts measure
 *
 * Several builds of the Rust one are told apart by turns where `ALTHAR_BUILDS` names them (`thin=…/a,fat=…/b`), and with
 * `ALTHAR_NODE_TOO=0` alone.
 *
 * The Node runtime runs with the native app's own flags and allocator setting, and a compile cache warmed by a run not
 * counted. Neither finds an agent: the home is empty and the PATH holds only the system's own.
 */
const RUNS = Number(process.env.ALTHAR_MEASURE ?? 0)
const REST = Number(process.env.ALTHAR_REST ?? 30_000)

/** Each runtime measured, by its name: the Rust one's builds, and the TypeScript's, which has no program of its own. */
const builds = (): ReadonlyMap<string, string | undefined> => {
  const named = (process.env.ALTHAR_BUILDS ?? '').split(',').filter((one) => one !== '')
  const rust = named.map((one) => [one.slice(0, one.indexOf('=')), one.slice(one.indexOf('=') + 1)] as const)
  const node = process.env.ALTHAR_NODE_TOO === '0' ? [] : [['node', undefined] as const]
  return new Map([...node, ...(rust.length === 0 ? [['rust', program()] as const] : rust)])
}

const root = join(import.meta.dirname, '../../..')
const bundle = join(root, 'apps/desktop/dist/runtime/runtime.js')

const kilobytes = (pid: number) => {
  const held = readFileSync(`/proc/${pid}/smaps_rollup`, 'utf8')
  const of = (name: string) => Number(new RegExp(`^${name}:\\s+(\\d+) kB`, 'm').exec(held)?.[1])
  return { pss: of('Pss'), anonymous: of('Pss_Anon'), private: of('Private_Clean') + of('Private_Dirty') }
}

/** How long a process has worked, in milliseconds, all its threads together: what is its own of an answer's time, whatever its client does with it. */
const working = (pid: number) => {
  const after = readFileSync(`/proc/${pid}/stat`, 'utf8').split(') ')[1]?.split(' ') ?? []
  return (Number(after[11]) + Number(after[12])) * 10
}

const median = (all: ReadonlyArray<number>) => all.toSorted((a, b) => a - b)[Math.floor(all.length / 2)] ?? NaN

describe.skipIf(RUNS === 0)('the two runtimes', () => {
  it.live(
    'are measured',
    () =>
      Effect.gen(function* () {
        const { database, worktreeRoot } = yield* quiet
        const cache = folder('cache')
        const run = (built: string | undefined, store: string) =>
          Effect.scoped(
            Effect.gen(function* () {
              const home = folder('home')
              mkdirSync(join(home, 'logs'))
              const env = {
                HOME: home,
                PATH: '/usr/bin:/bin',
                ALTHAR_LOGS: join(home, 'logs'),
                ALTHAR_ACCOUNTS: '0',
                ALTHAR_DEVELOPMENT: '0',
              }
              const profile = folder('profile')
              yield* Effect.promise(async () => {
                const from = new DatabaseSync(store, { readOnly: true })
                await backup(from, join(profile, 'althar.sqlite'))
                from.close()
              })
              const node = process.env.ALTHAR_NODE ?? process.execPath
              const from = performance.now()
              const runtime =
                built !== undefined
                  ? started(profile, worktreeRoot, env, [built])
                  : started(
                      profile,
                      worktreeRoot,
                      { ...env, ALTHAR_NODE: node, ALTHAR_COMPILE_CACHE: cache, GLIBC_TUNABLES: 'glibc.malloc.mmap_threshold=32768' },
                      [node, '--use-system-ca', '--max-semi-space-size=4', bundle],
                    )
              yield* Effect.promise(() => runtime.message('runtime-ready'))
              const ready = performance.now() - from
              const client = yield* clientOver(runtime.open())
              const home_ = yield* client.GetHome({ cached: true })
              const first = performance.now() - from
              assert.isAbove(home_.projects.length, 20)
              runtime.post({ type: 'first-screen' })
              yield* Effect.promise(() => sleep(REST))
              const held = kilobytes(runtime.pid)
              runtime.post({ type: 'shutdown' })
              yield* Effect.promise(() => runtime.exited)
              return { ready, first, ...held, store: join(profile, 'althar.sqlite') }
            }),
          )
        // Opened once by the runtime that writes: it says who the workspace is and keeps the cards the others then read.
        const { store } = yield* run(undefined, database)
        const all = new Map([...builds().keys()].map((name) => [name, [] as Array<Effect.Success<ReturnType<typeof run>>>]))
        for (let index = 0; index < RUNS; index += 1) for (const [name, built] of builds()) all.get(name)?.push(yield* run(built, store))
        const said = ([name, runs]: readonly [string, ReadonlyArray<Effect.Success<ReturnType<typeof run>>>]) => {
          const of = (key: 'ready' | 'first' | 'pss' | 'anonymous' | 'private', unit: number) => {
            const values = runs.map((one) => one[key] / unit)
            return `${median(values).toFixed(1)} (${Math.min(...values).toFixed(1)}–${Math.max(...values).toFixed(1)})`
          }
          return `${name}: ready ${of('ready', 1)} ms, first GetHome ${of('first', 1)} ms, PSS ${of('pss', 1024)} MB, anonymous ${of('anonymous', 1024)} MB, private ${of('private', 1024)} MB`
        }
        process.stderr.write(
          `Measured, median (least–most) of ${RUNS}, ${REST / 1000} s at rest, a store of ${(statSync(store).size / 1024 / 1024).toFixed(1)} MB\n${[...all].map(said).join('\n')}\n`,
        )
      }).pipe(Effect.scoped),
    30 * 60_000,
  )
})

/*
 * How long each takes to open a task's long thread, asked by a client of each over the same store: read again with nothing
 * moved, as every move of a thread reads it, after its worktree changed, and read afresh. The TypeScript's is in this
 * process, over a message channel.
 */
describe.skipIf(RUNS === 0)('a long thread', () => {
  it.live(
    'is measured',
    () =>
      Effect.gen(function* () {
        const store = yield* busy({ items: 5000, turns: 100, old: 200 })
        const { ts, rs, runtime } = yield* both(store)
        const [long] = store.tasks
        if (long === undefined) return assert.fail('no task')
        const known = new DatabaseSync(store.database, { readOnly: true })
        const { path } = known.prepare(`SELECT path FROM folders WHERE task_id = ? AND access = 'write'`).get(long.taskId) as {
          path: string
        }
        known.close()
        const lines: Array<string> = []
        for (const how of ['nothing moved', 'its worktree staged', 'afresh'] as const) {
          const took = { node: [] as Array<number>, rust: [] as Array<number> }
          const worked = working(runtime.pid)
          for (let index = 0; index < RUNS + 3; index += 1) {
            if (how === 'its worktree staged') {
              writeFileSync(join(path, `measured-${index}.ts`), 'export {}\n')
              execFileSync('git', ['add', '-A'], { cwd: path })
            }
            for (const [name, client] of [
              ['node', ts],
              ['rust', rs],
            ] as const) {
              const from = performance.now()
              yield* client.GetThread({ threadId: long.threadId, fresh: how === 'afresh' })
              took[name].push(performance.now() - from)
            }
          }
          lines.push(
            `${how}: node ${median(took.node.slice(3)).toFixed(1)} ms, rust ${median(took.rust.slice(3)).toFixed(1)} ms, of which its own work ${((working(runtime.pid) - worked) / (RUNS + 3)).toFixed(1)} ms`,
          )
        }
        process.stderr.write(`GetThread of 5,000 items, median of ${RUNS}\n${lines.join('\n')}\n`)
      }).pipe(Effect.scoped),
    30 * 60_000,
  )
})
