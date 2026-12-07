import { randomBytes } from 'node:crypto'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { MessageChannel } from 'node:worker_threads'

import { Api, clientProtocol, emitterPort } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer } from 'effect'
import { RpcClient } from 'effect/rpc'
import { TestClock } from 'effect/testing'

import { connection, services } from '../../../src/api/api'
import type { RuntimeOptions } from '../../../src/store/instance/config'
import { readHealth } from '../../../src/agents/tools/mcpHealth'
import { type Converse, readSetup, SetupHealth } from '../../../src/agents/tools/setupHealth'
import { Secrets } from '../../../src/connections/secrets'
import { homeWith } from '../../support/agentHome'
import { fakeAgents, fakeConnectors, late, onTestClock, ROOMY, roundsOf, runtime, settle } from '../../support/support'

/*
 * Settings' checks of how the person's servers and the rest of their setup stand, through the API: each agent's own
 * command asked, in a home of the test's own with a fake of each, and what they said kept for Settings; a runtime that
 * doesn't read the person's agents asks none.
 */

const commandId = () => `cmd_${randomBytes(16).toString('hex')}`

const connected = (agentConfigs: RuntimeOptions['agentConfigs']) =>
  Effect.gen(function* () {
    const channel = new MessageChannel()
    yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
    const context = yield* Layer.build(
      services({
        database: ':memory:',
        worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-worktrees-')),
        appVersion: '0.0.0-test',
        deviceName: 'Test Mac',
        agents: fakeAgents(),
        secrets: Secrets.memory(),
        connectors: fakeConnectors({}),
        busy: { machine: ROOMY },
        checksAppear: Duration.zero,
        ...(agentConfigs === undefined ? {} : { agentConfigs }),
      }),
    )
    yield* Effect.forkScoped(
      Layer.launch(
        connection(
          emitterPort(channel.port1, (data) => data),
          { kind: 'window' },
        ),
      ).pipe(Effect.provideContext(context)),
    )
    const protocol = yield* Layer.build(clientProtocol(emitterPort(channel.port2, (data) => data)))
    return yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
  })

describe('checking the person’s servers, through the API', () => {
  it.live('asks each agent’s own list command, and keeps what they said', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const home = homeWith({})
        const folder = join(home, 'althar-profile')
        const calls: Array<string> = []
        const run: NonNullable<NonNullable<RuntimeOptions['agentConfigs']>['run']> = async (command, args) => {
          calls.push([command, ...args].join(' '))
          if (command === 'claude') return { code: 0, output: 'linear: https://mcp.linear.app/mcp (HTTP) - ⚠ Needs authentication\n' }
          if (command === 'opencode') return { code: 0, output: '✗ notion  failed: Connection closed\n' }
          return { code: 127, output: 'Its `codex` command isn’t on this computer.' }
        }
        const client = yield* connected({ homeDir: home, folder, run, env: {} })
        yield* client.CheckServers({ commandId: commandId() })
        assert.deepStrictEqual(calls.sort(), ['claude mcp list', 'codex mcp list --json', 'opencode mcp list'])
        const kept = readHealth({ folder })
        assert.isNotNull(kept.checkedAt)
        assert.deepStrictEqual(Object.fromEntries(Object.entries(kept.servers).map(([name, agents]) => [name, Object.keys(agents)])), {
          linear: ['claude'],
          notion: ['opencode'],
        })
        assert.strictEqual(kept.servers['notion']?.opencode?.why, 'Connection closed')
      }),
    ),
  )

  it.live('asks none where this runtime doesn’t read the person’s agents', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const client = yield* connected(undefined)
        // Nothing to ask with, and nothing refused: the tiles read what was kept, which is nothing.
        assert.isUndefined(yield* client.CheckServers({ commandId: commandId() }))
      }),
    ),
  )
})

describe('checking the person’s own setup, through the API', () => {
  it.live('asks Claude Code and Codex what they load, the way this runtime talks to them, and keeps what it found', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const home = homeWith({})
        const folder = join(home, 'althar-profile')
        const asked: Array<string> = []
        const converse: Converse = async (command, args) => {
          asked.push([command, ...args.slice(0, 1)].join(' '))
          return undefined
        }
        const client = yield* connected({ homeDir: home, folder, env: {}, converse })
        yield* client.CheckSetup({ commandId: commandId() })
        assert.deepStrictEqual(asked.sort(), ['claude -p', 'codex app-server'])
        const kept = readSetup({ folder })
        assert.isNotNull(kept.checkedAt)
        assert.deepStrictEqual(kept.parts, [])
        // What Settings reads of it: nothing that doesn't load.
        assert.deepStrictEqual((yield* client.GetAgentTools({ projectId: null })).setup, [])
      }),
    ),
  )

  it.live('asks none where this runtime doesn’t read the person’s agents', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const client = yield* connected(undefined)
        assert.isUndefined(yield* client.CheckSetup({ commandId: commandId() }))
      }),
    ),
  )

  it.effect('asks the agents only as Settings opens, in a round of its own, and at most every few minutes', () => {
    const home = homeWith({})
    const folder = join(home, 'althar-profile')
    const asked: Array<string> = []
    const converse: Converse = async (command) => {
      asked.push(command)
      return undefined
    }
    return onTestClock(
      Effect.gen(function* () {
        // Launched, and a while after: while Settings stays closed, neither agent is started.
        yield* settle()
        yield* TestClock.adjust(Duration.minutes(10))
        yield* settle()
        assert.deepStrictEqual(asked, [])
        assert.strictEqual(yield* roundsOf('SetupHealth.ask'), 0)
        // Each round begins late, as on a busy machine: an opening waits for its own, and what it found is kept by then.
        yield* late()
        const setup = yield* SetupHealth
        yield* setup.check
        assert.deepStrictEqual([...asked].sort(), ['claude', 'codex'])
        assert.isNotNull(readSetup({ folder }).checkedAt)
        yield* settle()
        assert.strictEqual(yield* roundsOf('SetupHealth.ask'), 1)
        // Opened again a minute on, the files are read again and neither agent is asked; two openings at once share a round.
        yield* TestClock.adjust(Duration.minutes(1))
        yield* Effect.all([setup.check, setup.check], { concurrency: 'unbounded', discard: true })
        assert.lengthOf(asked, 2)
        yield* settle()
        assert.strictEqual(yield* roundsOf('SetupHealth.ask'), 2)
        // Five minutes after they were asked, the next opening asks both again.
        yield* TestClock.adjust(Duration.minutes(5))
        yield* setup.check
        assert.lengthOf(asked, 4)
        yield* settle()
        assert.strictEqual(yield* roundsOf('SetupHealth.ask'), 3)
      }).pipe(Effect.provide(runtime(':memory:', {}, { agentConfigs: { homeDir: home, folder, env: {}, converse } }))),
    )
  })
})
