import { chmodSync, mkdirSync, mkdtempSync, realpathSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'

import { agents, type AgentDefinition } from '@althar/provider-adapters'
import { Database, Ledger } from '@althar/persistence-sqlite'
import { removeTreeSync } from '@althar/testing'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'

import { backgroundLayer } from '../../src/kit/background/background'
import { UnknownAgent } from '../../src/kit/errors/errors'
import { type AgentEntry, Agents, RuntimeConfig, WebCrypto } from '../../src/store/instance/config'
import { Instance } from '../../src/store/instance/instance'

/*
 * What the vectors of the agents' area share (apps/runtime/crates/place/tests/agents/support.rs reads them): each case is a
 * person's home folder and a new store, the registry's own agents run in them, and what is done and read back, step by step.
 * Ids made meanwhile are said by their kind and the order they are first said in, and the case's folder as `$FOLDER`.
 */

/** When every case starts, on a clock only the case moves. */
export const STARTS = Date.parse('2026-11-02T09:00:00.000Z')

const one = (prefix: string, n = 1) => `${prefix}_${String(n).padStart(32, '0')}`
export const DEVICE = one('dev')
export const PERSON = one('act')

/** Who and what every case's store has. */
const BASE = [
  `INSERT INTO devices (id, name, created_at) VALUES ('${DEVICE}', 'Mac', '2026-11-01T09:00:00.000Z')`,
  `INSERT INTO actors (id, kind, display_name, created_at) VALUES ('${PERSON}', 'person', 'You', '2026-11-01T09:00:00.000Z')`,
]

export interface Ground {
  /** Statements run before the first step. */
  readonly seed?: ReadonlyArray<string>
  /** Folders, files and links in the case's folder, by path: null for a folder, `-> path` for a link, else what it holds; one in `bin` can be run. */
  readonly files?: Readonly<Record<string, string | null>>
  /** The environment, `$FOLDER` in it the case's folder; its home is `$FOLDER/home` and its programs `$FOLDER/bin`. */
  readonly env?: Readonly<Record<string, string>>
  /** Without a folder for accounts. */
  readonly noRoot?: boolean
}

/** What a case says, with ids and its folder by name. */
export const said = (words: string, folder: string) => {
  const made = new Map<string, string>()
  const counts = new Map<string, number>()
  return words
    .replaceAll(JSON.stringify(folder).slice(1, -1), '$FOLDER')
    .replace(/\b([a-z]+)_(?!0{16})[0-9a-f]{32}\b/g, (id: string, prefix: string) => {
      const known = made.get(id)
      if (known !== undefined) return known
      const count = (counts.get(prefix) ?? 0) + 1
      counts.set(prefix, count)
      made.set(id, `${prefix}#${count}`)
      return `${prefix}#${count}`
    })
}

/** JSON with each object's fields in order, so what is said first is the same in both languages. */
const inOrder = (value: unknown) =>
  JSON.stringify(value, (_, held: unknown) =>
    typeof held === 'object' && held !== null && !Array.isArray(held)
      ? Object.fromEntries(Object.entries(held).sort(([a], [b]) => (a < b ? -1 : 1)))
      : held,
  )

const fake = <A>(value: unknown) => value as A

/** The registry's agents as this system has them, in its order. */
export const definitions: ReadonlyArray<AgentDefinition> = Object.values(agents)

/** Runs `work` over a new store and folder; what it gives, as JSON, with ids and the folder said as above. */
export const overGround = <A, E, R>(
  ground: Ground,
  work: (folder: string) => Effect.Effect<A, E, R>,
  /** How an agent is reached; none is, where the case asks none anything. */
  reach: (agentId: string) => AgentEntry['transport'] = () => () => fake<ReturnType<AgentEntry['transport']>>(undefined),
) =>
  Effect.gen(function* () {
    const folder = yield* Effect.acquireRelease(
      Effect.sync(() => realpathSync(mkdtempSync(join(tmpdir(), 'althar-agent-vectors-')))),
      (made) => Effect.sync(() => removeTreeSync(made)),
    )
    for (const path of ['home', 'bin']) mkdirSync(join(folder, path))
    for (const [path, holds] of Object.entries(ground.files ?? {})) {
      const at = join(folder, path)
      mkdirSync(holds === null ? at : dirname(at), { recursive: true })
      if (holds === null) continue
      if (holds.startsWith('-> ')) symlinkSync(join(folder, holds.slice(3)), at)
      else writeFileSync(at, holds)
      if (path.startsWith('bin/')) chmodSync(at, 0o755)
    }
    // The agents read the environment of the process itself, which is the case's while it runs.
    yield* Effect.acquireRelease(
      Effect.sync(() => {
        const was = { ...process.env }
        for (const name of Object.keys(process.env)) delete process.env[name]
        Object.assign(process.env, { HOME: join(folder, 'home'), PATH: `${join(folder, 'bin')}:/usr/bin:/bin` })
        for (const [name, value] of Object.entries(ground.env ?? {})) process.env[name] = value.replaceAll('$FOLDER', folder)
        return was
      }),
      (was) =>
        Effect.sync(() => {
          for (const name of Object.keys(process.env)) delete process.env[name]
          Object.assign(process.env, was)
        }),
    )
    const list: ReadonlyArray<AgentEntry> = definitions.map((definition) => ({
      definition,
      transport: reach(definition.id),
    }))
    const store = Layer.mergeAll(
      Ledger.layer,
      Layer.succeed(
        Agents,
        Agents.of({
          list,
          get: (id) => {
            const entry = list.find((each) => each.definition.id === id)
            return entry === undefined ? Effect.fail(new UnknownAgent({ agentId: id })) : Effect.succeed(entry)
          },
        }),
      ),
      Layer.succeed(
        Instance,
        fake({ workspaceId: one('ws'), deviceId: DEVICE, personId: PERSON, systemId: one('act', 2), coordinatorId: PERSON }),
      ),
    ).pipe(
      Layer.provideMerge(Database.layer({ filename: ':memory:' })),
      Layer.provideMerge(WebCrypto),
      Layer.provideMerge(backgroundLayer),
      Layer.provideMerge(
        Layer.succeed(RuntimeConfig, {
          worktreeRoot: folder,
          appVersion: 'test',
          deviceName: 'Mac',
          ...(ground.noRoot === true ? {} : { accountsRoot: join(folder, 'accounts') }),
        }),
      ),
    )
    const done = yield* Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      yield* TestClock.setTime(STARTS)
      for (const statement of BASE) yield* sql.unsafe(statement)
      yield* sql.unsafe('PRAGMA foreign_keys = OFF')
      for (const statement of ground.seed ?? []) yield* sql.unsafe(statement.replaceAll('$FOLDER', folder))
      yield* sql.unsafe('PRAGMA foreign_keys = ON')
      return yield* work(folder)
    }).pipe(Effect.provide(store))
    return JSON.parse(said(inOrder(done), folder)) as A
  }).pipe(Effect.scoped)
