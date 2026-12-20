import { generateKeyPairSync, randomBytes, sign } from 'node:crypto'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { MessageChannel } from 'node:worker_threads'

import {
  Api,
  approvalHeaders,
  approvalMessage,
  approverEnrollmentMessage,
  clientProtocol,
  emitterPort,
  type MessageSender,
  type ThreadItem,
  type ThreadSnapshot,
} from '@althar/contracts'
import { scenarios } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Context, Duration, Effect, Layer } from 'effect'
import { RpcClient } from 'effect/rpc'
import { SqlClient } from 'effect/sql'
import { until } from '@althar/testing/effect'

import { connection, services } from '../../src/api/api'
import { AttestationVerifier } from '../../src/api/clients/attestation'
import { ClientIdentities } from '../../src/api/clients/identities'
import { Folders } from '../../src/workspace/projects/folders'
import { Instance } from '../../src/store/instance/instance'
import { Secrets } from '../../src/connections/secrets'

import { fakeAgents, fakeConnectors, repository, ROOMY } from '../support/support'

/*
 * A phone paired as a socket answers what its lead asks with its approval key (ADR-119): each answer approved on its
 * own, by a challenge bound to the call waiting and its state, and kept as the person's, given from that phone.
 */

const commandId = () => `cmd_${randomBytes(16).toString('hex')}`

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
      attestation: Layer.succeed(
        AttestationVerifier,
        AttestationVerifier.of({
          verify: () => Effect.succeed({ protection: 'secure_enclave', unlock: 'biometric', summary: {} }),
          freshen: Effect.void,
        }),
      ),
    }),
  )
  const instance = Context.get(context, Instance)
  const client = (sender: MessageSender, authenticated?: Parameters<typeof connection>[2]) =>
    Effect.gen(function* () {
      const channel = new MessageChannel()
      yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
      yield* Effect.forkScoped(
        Layer.launch(
          connection(
            emitterPort(channel.port1, (data) => data),
            sender,
            authenticated,
          ),
        ).pipe(Effect.provideContext(context)),
      )
      const protocol = yield* Layer.build(clientProtocol(emitterPort(channel.port2, (data) => data)))
      return yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
    })
  const connectionKey = generateKeyPairSync('ed25519').publicKey.export({ format: 'jwk' }).x ?? ''
  const device = yield* Context.get(context, ClientIdentities).register({ name: 'iPhone', publicKey: connectionKey, role: 'socket' })
  const window = yield* client({ kind: 'window' })
  const phone = yield* client(
    { kind: 'socket' },
    { workspaceId: instance.workspaceId, actorId: instance.personId, deviceId: device.deviceId, role: 'socket' },
  )
  // Its approval key, enrolled from the window's code and confirmed there.
  const key = generateKeyPairSync('ec', { namedCurve: 'P-256' })
  const publicKey = key.publicKey.export({ format: 'der', type: 'spki' }).toString('base64url')
  const signed = (message: string) =>
    sign('sha256', Buffer.from(message), { key: key.privateKey, dsaEncoding: 'der' }).toString('base64url')
  const enrollment = yield* window.CreateApproverEnrollment({ deviceId: device.deviceId })
  const enrolled = yield* phone.EnrollApprover({
    commandId: commandId(),
    enrollmentId: enrollment.enrollmentId,
    publicKey,
    platform: 'ios',
    attestation: ['attest'],
    signature: signed(approverEnrollmentMessage({ ...enrollment, publicKey, platform: 'ios' })),
  })
  yield* window.ConfirmApprover({ commandId: commandId(), approverId: enrolled.approverId })
  return {
    window,
    phone,
    phoneId: device.deviceId,
    approverId: enrolled.approverId,
    home: { personId: instance.personId },
    signed,
    grant: (path: string) => Context.get(context, Folders).allow(path),
    store: <A, E>(effect: Effect.Effect<A, E, SqlClient.SqlClient>) => effect.pipe(Effect.provideContext(context)),
  }
})

const idle = (thread: ThreadSnapshot) => thread.session !== null && !thread.session.turnRunning
const last = <K extends ThreadItem['kind']>(thread: ThreadSnapshot, kind: K) =>
  thread.items.findLast((item): item is Extract<ThreadItem, { kind: K }> => item.kind === kind)

describe("a phone's approved answer", () => {
  it.live("is the person's, given from that phone, bound to the call waiting as it was", () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { window, phone, phoneId, approverId, home, signed, grant, store } = yield* connected
        const project = yield* window.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        // Asking about more than what can't be undone, so a deploy asks.
        yield* window.SetProjectRules({ commandId: commandId(), projectId: project.id, allowEverything: false })
        const task = yield* window.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Deploy' })
        const { threadId } = task
        yield* window.StartSession({ commandId: commandId(), threadId, agentId: 'codex' })
        yield* until(window.GetThread({ threadId }), (thread) => idle(thread) && thread.items.length > 0)
        const asking = (body: string) =>
          Effect.gen(function* () {
            yield* window.Send({ commandId: commandId(), threadId, body, disposition: 'after_current' })
            const waiting = yield* until(window.GetThread({ threadId }), (thread) => thread.attention.length === 1)
            return waiting.attention[0]?.id ?? ''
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
        const approve = <A, E, R>(call: string, payload: object, send: Effect.Effect<A, E, R>) =>
          Effect.gen(function* () {
            const challenge = yield* phone.BeginApproval({ call, payload })
            return {
              challenge,
              sent: RpcClient.withHeaders(send, approvalHeaders(challenge.challengeId, signed(approvalMessage(challenge)))),
            }
          })

        // Without an approval, the phone is a socket, and can't allow what waits.
        const deploy = yield* asking(scenarios.commandChoices)
        const allow = { commandId: commandId(), attentionId: deploy, decision: 'allow' as const }
        const refused = yield* Effect.flip(phone.Answer(allow))
        assert.strictEqual((refused as { readonly reason?: string }).reason, 'PersonRequired')
        // Approved, it does: its challenge bound the call waiting, open, at its revision.
        const allowing = yield* approve('Answer', allow, phone.Answer(allow))
        assert.deepInclude(allowing.challenge.subject, { attentionId: deploy, projectId: project.id })
        assert.match(allowing.challenge.revision, new RegExp(`^attention:${deploy}:open:\\d+$`))
        yield* allowing.sent
        const allowed = yield* settled
        assert.deepStrictEqual(yield* decided(deploy), [
          { decidedByActorId: home.personId, senderKind: 'paired_device', senderDeviceId: phoneId },
        ])
        assert.deepStrictEqual(last(allowed, 'tool_call')?.content.answeredFrom, {
          kind: 'paired_device',
          deviceId: phoneId,
          device: 'iPhone',
        })

        // A question the lead asks, answered the same way.
        yield* window.Send({ commandId: commandId(), threadId, body: scenarios.questions, disposition: 'after_current' })
        const waiting = yield* until(window.GetThread({ threadId }), (thread) => thread.attention.length === 1)
        const question = waiting.attention[0]
        const answers = Object.fromEntries(
          (question?.question?.fields ?? []).map((field) => [field.id, { values: [field.options[0]?.value ?? ''] }]),
        )
        const answer = { commandId: commandId(), attentionId: question?.id ?? '', answers }
        const answering = yield* approve('AnswerQuestion', answer, phone.AnswerQuestion(answer))
        yield* answering.sent
        const answered = yield* settled
        assert.deepStrictEqual(yield* decided(question?.id ?? ''), [
          { decidedByActorId: home.personId, senderKind: 'paired_device', senderDeviceId: phoneId },
        ])
        assert.deepStrictEqual(last(answered, 'question')?.content.answeredFrom, {
          kind: 'paired_device',
          deviceId: phoneId,
          device: 'iPhone',
        })

        // Answered at the window meanwhile, what the phone approved is stale: it is told the call as it is now.
        const again = yield* asking(scenarios.commandChoices)
        const late = { commandId: commandId(), attentionId: again, decision: 'allow' as const }
        const lateApproval = yield* approve('Answer', late, phone.Answer(late))
        yield* window.Answer({ commandId: commandId(), attentionId: again, decision: 'reject' })
        yield* settled
        const stale = (yield* Effect.flip(lateApproval.sent)) as { readonly code?: { readonly _tag: string; readonly revision?: string } }
        assert.strictEqual(stale.code?._tag, 'ApprovalStale')
        assert.notStrictEqual(stale.code?.revision, lateApproval.challenge.revision)
        assert.deepStrictEqual(
          (yield* decided(again)).map((decision) => decision.senderKind),
          ['window'],
        )
        assert.strictEqual(lateApproval.challenge.approverId, approverId)
      }),
    ),
  )
})
