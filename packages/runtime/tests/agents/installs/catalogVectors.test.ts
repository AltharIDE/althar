import type { AcpConnection } from '@althar/contracts'
import { vectors } from '@althar/testing/vectors'
import { until } from '@althar/testing/effect'
import { it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'
import { afterAll, describe } from 'vitest'

import { AgentCatalog } from '../../../src/agents/installs/agentCatalog'
import { Installs } from '../../../src/agents/installs/installs'
import { Agents, RuntimeConfig } from '../../../src/store/instance/config'
import { DEVICE, type Ground, overGround } from '../../support/agentVectors'

/*
 * The agents a person connects themselves, for the Rust to keep the same (apps/runtime/crates/place/tests/agents/
 * catalog.rs): each case is a store and the times the runtime is opened on it, what is asked each time, and after each
 * what the catalog says, what is kept and which of them are among the agents. A check that passes needs an agent that
 * does, which is a scenario of the conformance suite's.
 */

const { vector, kept } = vectors(new URL('../../../../../apps/runtime/crates/place/tests/vectors/catalog.json', import.meta.url))

type Step =
  | { readonly do: 'save'; readonly connection: object }
  | { readonly do: 'check' | 'remove'; readonly id: string }
  | { readonly do: 'read' }
  | { readonly do: 'refresh'; readonly status?: number; readonly json?: unknown; readonly text?: string; readonly spaces?: number }
  | { readonly do: 'sql'; readonly sql: string }

const AT = '2026-11-02T09:00:00.000Z'
const one = (prefix: string) => `${prefix}_${'1'.padStart(32, '0')}`
const setting = (key: string, value: string) =>
  `INSERT INTO settings (key, value, updated_at) VALUES ('${key}', '${value.replaceAll("'", "''")}', '${AT}')`

const connection = (more: Partial<AcpConnection> = {}): AcpConnection => ({
  id: 'acp-example',
  name: 'Example',
  command: '/nowhere/missing-agent',
  args: ['acp', '--quiet'],
  mode: 'ask',
  readerMode: 'read',
  modeOption: 'mode',
  modelOption: 'model',
  effortOption: null,
  held: {},
  registryId: null,
  registryVersion: null,
  ...more,
})
const save = (more: Partial<Record<keyof AcpConnection, unknown>> = {}): Step => ({
  do: 'save',
  connection: connection(more as Partial<AcpConnection>),
})
const saved = (id: string, state: string, more: Partial<AcpConnection> = {}, version: string | null = null) =>
  setting(`acp:${DEVICE}:${id}`, JSON.stringify({ connection: connection({ id, ...more }), state, reason: null, version }))

const listed = (id: string, more: object = {}) => ({
  id,
  name: id,
  version: '1.2.3',
  repository: 'https://example.test/source',
  distribution: { npx: { package: `${id}@1.2.3`, env: { EXTRA: 'kept' } } },
  ...more,
})
const REGISTRY = {
  version: '1',
  agents: [
    ...['pi-acp', 'muse-code', 'letta', 'devin'].map((id) => listed(id)),
    listed('described', { description: 'What it does', website: 'https://example.test/setup' }),
    listed('by-uvx', { distribution: { uvx: { package: 'by-uvx==1.2.3', args: ['--acp'] } } }),
    listed('elsewhere', { repository: undefined, distribution: { binary: { 'missing-platform': { cmd: 'missing' } } } }),
  ],
}

const CASES: Readonly<Record<string, { readonly seed?: ReadonlyArray<string>; readonly opened: ReadonlyArray<ReadonlyArray<Step>> }>> = {
  'saved, saved again, and removed': {
    opened: [
      [
        { do: 'read' },
        save(),
        save({ name: 'Edited', env: { KEY: 'made-up-for-a-test' }, held: { a: 'b' }, effortOption: 'effort' }),
        save({ id: 'acp-another', command: 'npx', args: [] }),
        { do: 'remove', id: 'claude-code' },
        { do: 'remove', id: 'acp-example' },
      ],
      [{ do: 'read' }, save(), { do: 'remove', id: 'acp-another' }],
    ],
  },
  'refused, by what isn’t right': {
    opened: [
      [
        save(),
        save({ id: '../not-a-connection' }),
        save({ id: 'acp-' }),
        save({ name: '' }),
        save({ name: 'n'.repeat(161) }),
        save({ command: '' }),
        save({ args: Array.from({ length: 101 }, () => 'a') }),
        save({ env: { 'NOT A NAME': 'x' } }),
        save({ command: 'a\0b' }),
        save({ command: ' example' }),
        save({ command: 'example\u00a0' }),
        ...['bypassPermissions', 'YOLO', 'auto-approve', 'autoedit', 'full access', 'Always allow', 'unrestricted', 'brave'].map((mode) =>
          save({ mode }),
        ),
        save({ readerMode: 'auto edit' }),
        save({ mode: null, readerMode: null }),
        { do: 'check', id: 'acp-missing' },
        save({ command: 'npx', args: ['--yes', 'droid@1.12.1', 'exec'] }),
        { do: 'check', id: 'acp-example' },
        save({ command: '/usr/local/bin/devin' }),
        { do: 'check', id: 'acp-example' },
        save({ registryId: 'devin' }),
        { do: 'check', id: 'acp-example' },
      ],
    ],
  },
  'checked, where its program isn’t there': {
    opened: [[save(), { do: 'check', id: 'acp-example' }, { do: 'check', id: 'acp-example' }, save()]],
  },
  'checked, with a secret among what its program is given': {
    opened: [[save({ args: ['--api-key=made-up-for-a-test', '--quiet'] }), { do: 'check', id: 'acp-example' }]],
  },
  'checked, where the result can’t be kept': {
    opened: [
      [
        save(),
        {
          do: 'sql',
          sql: `CREATE TRIGGER full BEFORE UPDATE ON settings WHEN NEW.value LIKE '%"state":"failed"%' BEGIN SELECT RAISE(ABORT, 'full'); END`,
        },
        { do: 'check', id: 'acp-example' },
        { do: 'sql', sql: 'DROP TRIGGER full' },
        { do: 'check', id: 'acp-example' },
      ],
    ],
  },
  'left as it is while a conversation is open on it': {
    opened: [
      [
        save(),
        {
          do: 'sql',
          sql: `INSERT INTO provider_sessions (id, project_id, thread_id, agent_id, state, started_at) VALUES ('${one('sess')}', '${one('proj')}', '${one('thr')}', 'acp-example', 'active', '${AT}')`,
        },
        save({ name: 'Edited' }),
        { do: 'check', id: 'acp-example' },
        { do: 'remove', id: 'acp-example' },
        { do: 'sql', sql: `UPDATE provider_sessions SET ended_at = '${AT}'` },
        { do: 'remove', id: 'acp-example' },
      ],
    ],
  },
  'opened again as each was left': {
    seed: [
      saved('acp-a-checking', 'checking'),
      saved('acp-b-blocked', 'ready', { command: 'devin' }, '1'),
      saved('acp-c-ready', 'ready', {}, '1.2.3'),
      saved('acp-d-failed', 'failed'),
      setting(`acp:${DEVICE}:acp-e-broken`, 'invalid'),
      saved('acp-F', 'ready', {}, '1'),
      setting(`acp-revision:${DEVICE}`, 'invalid'),
    ],
    opened: [
      [{ do: 'read' }, save({ id: 'acp-c-ready' })],
      [{ do: 'read' }, { do: 'remove', id: 'acp-c-ready' }],
    ],
  },
  'a catalog kept that can’t be read': {
    seed: [setting(`acp-registry:${DEVICE}`, '{}'), setting(`acp-revision:${DEVICE}`, '-4')],
    opened: [[{ do: 'read' }, { do: 'refresh', json: REGISTRY }]],
  },
  'the registry, read again and kept': {
    seed: [setting(`acp-revision:${DEVICE}`, '41')],
    opened: [
      [
        { do: 'refresh', json: REGISTRY },
        { do: 'refresh', status: 503 },
        { do: 'refresh', json: [listed('alone')] },
      ],
      [{ do: 'read' }],
    ],
  },
  'a registry that can’t be read': {
    opened: [
      [
        { do: 'refresh', json: [listed('twice'), listed('twice')] },
        { do: 'refresh', json: [listed('another', { version: '9' })] },
        { do: 'refresh', text: '{}', spaces: 2_000_001 },
        { do: 'refresh', json: [listed('a', { distribution: { binary: {} } })] },
      ],
    ],
  },
}

const SEED = [
  `INSERT INTO runtime_instances (id, device_id, pid, app_version, started_at) VALUES ('${one('rt')}', '${DEVICE}', 1, 'test', '${AT}')`,
  `INSERT INTO projects (id, name, slug, created_by_actor_id, created_at) VALUES ('${one('proj')}', 'Shop', 'shop', '${one('act')}', '${AT}')`,
  `INSERT INTO threads (id, project_id, kind, owner_actor_id, created_at) VALUES ('${one('thr')}', '${one('proj')}', 'coordinator', '${one('act')}', '${AT}')`,
]

const take = (step: Step, answers: Array<Response>) =>
  Effect.gen(function* () {
    const catalog = yield* AgentCatalog
    const sql = yield* SqlClient.SqlClient
    switch (step.do) {
      case 'save':
        return yield* catalog.save(step.connection as AcpConnection)
      case 'check':
        return yield* catalog.check(step.id)
      case 'remove':
        return yield* catalog.remove(step.id)
      case 'sql':
        yield* sql.unsafe(step.sql)
        return null
      case 'refresh':
        answers.push(new Response((step.text ?? JSON.stringify(step.json)) + ' '.repeat(step.spaces ?? 0), { status: step.status ?? 200 }))
        return (yield* catalog.read(true)).refreshing
      default:
        return null
    }
  }).pipe(
    Effect.map((gave) => ({ gave }) as object),
    Effect.catch((error) => Effect.succeed({ refused: (error as { code?: unknown }).code, words: (error as Error).message })),
  )

// An agent's program is looked for by Linux's paths.
describe.skipIf(process.platform === 'win32')('the agents a person connects, as vectors', () => {
  afterAll(kept)

  for (const [name, { seed, opened }] of Object.entries(CASES))
    it.effect(name, () =>
      Effect.gen(function* () {
        const ground: Ground = { seed: [...SEED, ...(seed ?? [])] }
        const answers: Array<Response> = []
        const output = yield* overGround(ground, () =>
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const agents = yield* Agents
            const config = yield* RuntimeConfig
            const each: Array<Array<unknown>> = []
            for (const steps of opened) {
              for (const agent of agents.list) if (agent.definition.id.startsWith('acp-')) agents.remove?.(agent.definition.id)
              const services = AgentCatalog.layer.pipe(
                Layer.provide(Installs.layer({ search: { env: { PATH: '' }, dirs: [] } })),
                Layer.provide(
                  Layer.succeed(RuntimeConfig, { ...config, fetch: async () => answers.shift() ?? Promise.reject(new Error('offline')) }),
                ),
              )
              const gave: Array<unknown> = []
              yield* Effect.gen(function* () {
                const catalog = yield* AgentCatalog
                for (const step of steps) {
                  const gives = yield* take(step, answers)
                  const view = yield* TestClock.withLive(
                    until(catalog.read(), (now) => !now.refreshing && now.connections.every((one) => one.state !== 'checking')),
                  )
                  gave.push({
                    ...gives,
                    view,
                    settings: yield* sql`SELECT key, value, updated_at FROM settings ORDER BY key`.values,
                    processes:
                      yield* sql`SELECT executable, args_redacted, purpose, state, pid, launched_at, ended_at FROM processes ORDER BY rowid`
                        .values,
                    told: yield* sql`SELECT aggregate_type, aggregate_id, aggregate_revision FROM change_log ORDER BY rowid`.values,
                    agents: agents.list
                      .filter((agent) => agent.definition.id.startsWith('acp-'))
                      .map((agent) => {
                        const transport = agent.transport('/')
                        return [agent.definition.id, transport._tag === 'Process' ? transport.expectedVersion : null]
                      }),
                  })
                }
              }).pipe(Effect.provide(services))
              each.push(gave)
            }
            return each
          }),
        )
        vector(name, { ground, opened }, output)
      }),
    )
})
