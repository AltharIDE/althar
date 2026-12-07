import type { MessageSender } from '@althar/contracts'
import { ActorId, CommandEnvelope, CommandId, DeviceId, Ids, newId, now } from '@althar/domain'
import { Effect, Schema } from 'effect'

import { Instance } from '../instance/instance'
import { CurrentClient } from '../instance/clientContext'

/**
 * A command, ready to send: from the person using this profile unless another
 * actor, such as the coordinator, issues it. A client gives its own id, so a
 * retry is answered from the first one's receipt.
 */
export const envelope = (commandType: string, payload: unknown, commandId?: string, actorId?: ActorId) =>
  Effect.gen(function* () {
    const instance = yield* Instance
    const client = yield* CurrentClient
    return new CommandEnvelope({
      commandId:
        commandId === undefined ? yield* newId(Ids.command) : yield* Effect.orDie(Schema.decodeUnknownEffect(CommandId)(commandId)),
      commandType,
      schemaVersion: 1,
      actorId:
        actorId ?? (client === undefined ? instance.personId : yield* Effect.orDie(Schema.decodeUnknownEffect(ActorId)(client.actorId))),
      deviceId: client === undefined ? instance.deviceId : yield* Effect.orDie(Schema.decodeUnknownEffect(DeviceId)(client.deviceId)),
      issuedAt: yield* now,
      payload,
    })
  })

/**
 * Where an answer came from, as its decision keeps it: the kind of client it came over, and the device that sent it, as
 * its envelope says. Without a sender, Althar gave it itself, from no device.
 */
export const decidedFrom = (sender: MessageSender | undefined, said?: CommandEnvelope) =>
  sender === undefined || sender.kind === 'internal' || said === undefined
    ? { senderKind: 'internal' as const, senderDeviceId: null }
    : { senderKind: sender.kind, senderDeviceId: said.deviceId }
export type DecidedFrom = ReturnType<typeof decidedFrom>
