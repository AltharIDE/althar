import { randomBytes } from 'node:crypto'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { MessageChannel } from 'node:worker_threads'

import { Api, clientProtocol, emitterPort } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Fiber, Layer, Option, Stream } from 'effect'
import { RpcClient } from 'effect/rpc'

import { startHost } from '../src/host'
import { Secrets } from '../src/connections/secrets'
import { fakeAgents, repository, ROOMY } from './support/support'

const commandId = () => `cmd_${randomBytes(16).toString('hex')}`

describe('the host', () => {
  it.live('starts the runtime, serves a window over its port, and answers what a host reads for itself', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const host = yield* startHost({
          database: ':memory:',
          worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-host-work-')),
          appVersion: 'test',
          deviceName: 'Host',
          agents: fakeAgents(),
          secrets: Secrets.memory(),
          busy: { machine: ROOMY },
        })
        assert.match(host.workspaceId, /^home_/)
        assert.isAbove(host.toolPort, 0)

        // A project the host opens on its own word, as an operator does, and one a window opens by the grant the host gave it.
        const opened = yield* host.openProject(repository())
        const channel = new MessageChannel()
        yield* Effect.forkScoped(
          host.serve(
            emitterPort(channel.port1, (data) => data),
            'window',
          ),
        )
        const protocol = yield* Layer.build(clientProtocol(emitterPort(channel.port2, (data) => data)))
        const api = yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
        const chosen = yield* api.OpenProject({ commandId: commandId(), grant: yield* host.allowFolder(repository()) })
        assert.sameMembers(
          (yield* api.ListProjects()).projects.map((project) => project.id),
          [opened.projectId, chosen.id],
        )

        assert.strictEqual((yield* host.size)?.projects, 2)
        assert.deepStrictEqual(yield* host.work, { leads: 0, reviews: 0, runs: 0, left: 0, terminals: 0 })
        const names = yield* host.names
        assert.includeMembers(
          names.projects.map((project) => project.name),
          [opened.name, chosen.name],
        )
        const facts = yield* host.facts(opened.coordinatorThreadId)
        assert.isAbove(facts.migrations.length, 0)
        assert.deepStrictEqual(facts.thread, { taskId: null, projectId: opened.projectId })
        assert.include(
          facts.agents.map((agent) => agent.id),
          'claude-code',
        )

        // A project removed is over: said as it goes, and found among others asked about.
        const settled = yield* Effect.forkScoped(Stream.runHead(host.settling))
        assert.deepStrictEqual(yield* host.settledAmong([opened.projectId, chosen.id]), [])
        yield* api.RemoveProject({ commandId: commandId(), projectId: chosen.id })
        assert.deepStrictEqual(yield* host.settledAmong([opened.projectId, chosen.id]), [chosen.id])
        assert.deepStrictEqual(yield* Fiber.join(settled), Option.some([chosen.id]))
      }),
    ),
  )
})
