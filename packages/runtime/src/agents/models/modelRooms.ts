import { isAgentDefault, knownModelName, type ModelRoom } from '@althar/contracts'
import { Effect, Option } from 'effect'

import { Accounts } from '../accounts/accounts'
import { Agents } from '../../store/instance/config'
import { Installs, isInstalled } from '../installs/installs'
import { Limits } from '../accounts/limits'
import { Models, takesWork } from './models'
import { SignIns } from '../accounts/signIns'
import { onPlanProvider } from './usableModels'

/*
 * How much room each model has where work on it would start, for the
 * pickers: the account Limits would pick for it (as steering does, so the
 * figure a picker shows is the one a step goes by), and that account's
 * tightest window as last read, a model's own window (Opus's week) counted.
 * A model on a key, or on a plan nothing reads, has none; the picker says
 * why from the plan usage itself.
 */
export const modelRooms = (projectId?: string) =>
  Effect.gen(function* () {
    const agents = yield* Agents
    const models = yield* Models
    const signIns = yield* SignIns
    const installs = yield* Installs
    const limits = yield* Limits
    const accounts = yield* Accounts
    const catalog = yield* models.catalog
    const rooms: ModelRoom[] = []
    for (const entry of agents.list) {
      const agentId = entry.definition.id
      const offered = catalog.find((one) => one.agentId === agentId)
      // Turned off, no picker offers its models, so none has room to show.
      if (offered === undefined || offered.off) continue
      if (!isInstalled(installs, entry.definition) || (yield* signIns.of(agentId)) === 'signed_out') continue
      const several = (yield* accounts.of(agentId)).length > 1
      for (const model of offered.models) {
        if (isAgentDefault(model) || !takesWork(offered, model.id)) continue
        // A model's own window counts beside the plan's, by its id or its name, as Limits ranks it.
        const named = `${model.id} ${knownModelName({ id: agentId, name: entry.definition.name }, model)}`
        const starts = yield* limits.pick({ agentId, model: named, ...(projectId === undefined ? {} : { projectId }) }).pipe(Effect.option)
        if (Option.isNone(starts)) continue
        const account = yield* signIns.account(starts.value)
        // On a plan: the account's, or the plan the model's provider is (OpenCode Go).
        if (account.status === 'signed_out') continue
        if (account.paidBy !== 'plan' && !onPlanProvider(entry.definition, entry.definition.signIn.providers?.of(model.id))) continue
        const room = yield* limits.room(starts.value.id, named)
        if (Option.isNone(room)) continue
        // Marked out of usage by the one rule steering goes by: the figure above is its last read, which the picker mustn't pass for room.
        const out = yield* limits.exhaustedAccount(starts.value.id, { model: named }).pipe(Effect.orElseSucceed(() => Option.none()))
        rooms.push({
          agentId,
          model: model.id,
          accountId: starts.value.id,
          accountName: starts.value.name,
          several,
          leftPercent: room.value.leftPercent,
          resetsAt: room.value.resetsAt,
          kind: room.value.kind,
          label: room.value.label,
          ...(Option.isSome(out) ? { outUntil: out.value.until } : {}),
        })
      }
    }
    return rooms
  })
