import { generateKeyPairSync, randomBytes } from 'node:crypto'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { MessageChannel } from 'node:worker_threads'

import { Api, clientProtocol, emitterPort, type ThreadItem, type ThreadSnapshot } from '@althar/contracts'
import { scenarios } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Context, Duration, Effect, Layer } from 'effect'
import { RpcClient } from 'effect/rpc'
import { SqlClient } from 'effect/sql'
import { until } from '@althar/testing/effect'

import { connection, services } from '../../src/api/api'
import { ClientIdentities } from '../../src/api/clients/identities'
import { Folders } from '../../src/workspace/projects/folders'
import { Instance } from '../../src/store/instance/instance'
import { Secrets } from '../../src/connections/secrets'
import type { DecisionSender } from '../../src/store/records/envelope'

import { fakeAgents, fakeConnectors, repository, ROOMY } from '../support/support'

/*
 * An answer given over a second connection (DEV-132): the person's phone, paired with the workspace, answers what the window
 * shows as waiting, and so does the command line's own task, served as a window. The record keeps who answered and from
 * which device, and the window's thread says where.
 */

const commandId = () => `cmd_${randomBytes(16).toString('hex')}`

/** One runtime, and three clients of it: the app's window, a phone paired with the workspace, and the command line. */
const connected = Effect.gen(function* () {
  const context = yield* Layer.build(
    services({
      database: ':memory:',
      worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-worktrees-')),
      appVersion: '0.0.0-test',
      deviceName: 'Test Mac',
      agents: fakeAgents(),
      secrets: Secrets.memory(),
      connectors: fakeConnectors({}),
      accountsRoot: mkdtempSync(join(tmpdir(), 'althar-accounts-')),
      artifactsRoot: mkdtempSync(join(tmpdir(), 'althar-artifacts-')),
      busy: { machine: ROOMY },
      checksAppear: Duration.zero,
    }),
  )
  const client = (sender: DecisionSender) =>
    Effect.gen(function* () {
      const channel = new MessageChannel()
      yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
      yield* Effect.forkScoped(
        Layer.launch(
          connection(
            emitterPort(channel.port1, (data) => data),
            sender,
          ),
        ).pipe(Effect.provideContext(context)),
      )
      const protocol = yield* Layer.build(clientProtocol(emitterPort(channel.port2, (data) => data)))
      return yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
    })
  const publicKey = generateKeyPairSync('ed25519').publicKey.export({ format: 'jwk' }).x ?? ''
  const phone = yield* Context.get(context, ClientIdentities).register({ name: 'iPhone', publicKey, role: 'paired_device' })
  const instance = Context.get(context, Instance)
  return {
    window: yield* client({ kind: 'window' }),
    phone: yield* client({ kind: 'paired_device', deviceId: phone.deviceId }),
    terminal: yield* client({ kind: 'command_line' }),
    phoneId: phone.deviceId,
    home: { personId: instance.personId, deviceId: instance.deviceId },
    grant: (path: string) => Context.get(context, Folders).allow(path),
    store: <A, E>(effect: Effect.Effect<A, E, SqlClient.SqlClient>) => effect.pipe(Effect.provideContext(context)),
  }
})

const idle = (thread: ThreadSnapshot) => thread.session !== null && !thread.session.turnRunning
const last = <K extends ThreadItem['kind']>(thread: ThreadSnapshot, kind: K) =>
  thread.items.findLast((item): item is Extract<ThreadItem, { kind: K }> => item.kind === kind)

describe('an answer given over another connection', () => {
  it.live('keeps who answered and from which device, and the thread says where', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { window, phone, terminal, phoneId, home, grant, store } = yield* connected
        const project = yield* window.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        // Asking about more than what can't be undone, so a deploy asks.
        yield* window.SetProjectRules({ commandId: commandId(), projectId: project.id, allowEverything: false })
        const task = yield* window.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Deploy' })
        const { threadId } = task
        yield* window.StartSession({ commandId: commandId(), threadId, agentId: 'codex' })
        yield* until(window.GetThread({ threadId }), (thread) => idle(thread) && thread.items.length > 0)
        const asking = (body: string, by = window) =>
          Effect.gen(function* () {
            yield* by.Send({ commandId: commandId(), threadId, body, disposition: 'after_current' })
            const waiting = yield* until(window.GetThread({ threadId }), (thread) => thread.attention.length === 1)
            return waiting.attention[0]
          })
        const settled = until(window.GetThread({ threadId }), (thread) => idle(thread) && thread.attention.length === 0)
        const decided = (attentionId: string) =>
          store(
            Effect.flatMap(
              SqlClient.SqlClient,
              (sql) => sql<{ decidedByActorId: string; senderKind: string | null; senderDeviceId: string | null }>`
                SELECT d.decided_by_actor_id, d.sender_kind, d.sender_device_id FROM decisions d
                JOIN attention_requests a ON a.id = ${attentionId}
                  AND (d.attention_request_id = a.id OR d.permission_request_id = a.permission_request_id)`,
            ),
          )

        // The phone allows what the window shows waiting.
        const deploy = yield* asking(scenarios.commandChoices)
        yield* phone.Answer({ commandId: commandId(), attentionId: deploy?.id ?? '', decision: 'allow' })
        const allowed = yield* settled
        assert.deepStrictEqual(yield* decided(deploy?.id ?? ''), [
          { decidedByActorId: home.personId, senderKind: 'paired_device', senderDeviceId: phoneId },
        ])
        const call = last(allowed, 'tool_call')
        assert.deepStrictEqual(call?.content.answeredFrom, { kind: 'paired_device', deviceId: phoneId, device: 'iPhone' })

        // It answers a question the lead asks, too.
        const question = yield* asking(scenarios.questions)
        const answers = Object.fromEntries(
          (question?.question?.fields ?? []).map((field) => [field.id, { values: [field.options[0]?.value ?? ''] }]),
        )
        yield* phone.AnswerQuestion({ commandId: commandId(), attentionId: question?.id ?? '', answers })
        const answered = yield* settled
        assert.deepStrictEqual(yield* decided(question?.id ?? ''), [
          { decidedByActorId: home.personId, senderKind: 'paired_device', senderDeviceId: phoneId },
        ])
        const asked = last(answered, 'question')
        assert.strictEqual(asked?.content.state, 'answered')
        assert.deepStrictEqual(asked?.content.answeredFrom, { kind: 'paired_device', deviceId: phoneId, device: 'iPhone' })

        // What the window answers is kept as the window's, on this computer.
        const again = yield* asking(scenarios.commandChoices)
        yield* window.Answer({ commandId: commandId(), attentionId: again?.id ?? '', decision: 'reject' })
        const refused = yield* settled
        assert.deepStrictEqual(yield* decided(again?.id ?? ''), [
          { decidedByActorId: home.personId, senderKind: 'window', senderDeviceId: home.deviceId },
        ])
        const turnedDown = refused.items.find((item) => item.kind === 'tool_call' && item.content.declined)
        assert.deepStrictEqual(turnedDown?.kind === 'tool_call' ? turnedDown.content.answeredFrom : undefined, {
          kind: 'window',
          deviceId: home.deviceId,
          device: 'Test Mac',
        })

        // The command line asks and answers with a window's powers, and its answer is kept as the command line's.
        const fromTerminal = yield* asking(scenarios.commandChoices, terminal)
        yield* terminal.Answer({ commandId: commandId(), attentionId: fromTerminal?.id ?? '', decision: 'allow' })
        const ran = yield* settled
        assert.deepStrictEqual(yield* decided(fromTerminal?.id ?? ''), [
          { decidedByActorId: home.personId, senderKind: 'command_line', senderDeviceId: home.deviceId },
        ])
        // The deploy it allowed, after the lead's question, whose call the thread shows last.
        const deployed = ran.items.findLast((item) => item.kind === 'tool_call' && item.content.title === 'Run make deploy')
        assert.deepStrictEqual(deployed?.kind === 'tool_call' ? deployed.content.answeredFrom : undefined, {
          kind: 'command_line',
          deviceId: home.deviceId,
          device: 'Test Mac',
        })
      }),
    ),
  )
})
