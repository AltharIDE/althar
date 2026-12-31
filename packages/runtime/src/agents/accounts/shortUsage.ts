import type { ShortUsage } from '@althar/contracts'
import { Clock, Effect, Option } from 'effect'

import type { PlanStep } from '../../store/plans/parameters'
import { isAgentOff } from '../models/preferences'
import { Limits, NEARLY_OUT, outStep, type Room, roomWords, whoWords } from './limits'

/*
 * A plan's steps whose model is short of usage (Limits' `short`), and what the project's rule for usage limits then does:
 * said before the plan starts, on its card and in what propose_plan answers, from the one reading of both.
 */

/** The steps of a plan, by who does each, that are short of usage now; none for a step nothing is read of. */
export const shortSteps = (projectId: string, steps: ReadonlyArray<PlanStep>) =>
  Effect.gen(function* () {
    const limits = yield* Limits
    const found: Array<ShortUsage> = []
    for (const step of steps) {
      // Turned off, its work goes elsewhere as it starts, whatever it has left.
      if (step.skipped || (yield* isAgentOff(step.agentId))) continue
      const room = Option.getOrUndefined(yield* limits.short(step.agentId, projectId, step.model ?? undefined))
      if (room === undefined) continue
      found.push({
        step: step.key,
        agentId: step.agentId,
        model: step.model,
        leftPercent: room.leftPercent,
        resetsAt: room.resetsAt,
        kind: room.kind,
        label: room.label,
        // With no reset known there is nothing to wait for: the person is asked (`waitOrAsk`).
        rule: room.rule === 'wait' && room.resetsAt === null ? 'ask' : room.rule,
        atStart: room.leftPercent < NEARLY_OUT,
      })
    }
    return found
  })

/** What the rule does with a step that is short, as propose_plan's answer says it. */
const thenWords = (short: ShortUsage): string => {
  const { work, waits } = outStep[short.step]
  const when = !short.atStart ? 'Once it runs out' : short.resetsAt === null ? 'As it starts' : 'Started before then'
  switch (short.rule) {
    case 'wait':
      return `${when}, ${work} ${waits} for the reset, as this project's rule says.`
    case 'ask':
      return `${when}, the person is asked where ${work} goes, as this project's rule says.`
    case 'move':
      return `${when}, ${work} goes to another model with room, where there is one, as this project's rule says.`
  }
}

/** A plan's short steps as propose_plan's answer says them, after a space; nothing where none is. */
export const shortLine = (projectId: string, steps: ReadonlyArray<PlanStep>) =>
  Effect.gen(function* () {
    const limits = yield* Limits
    const now = yield* Clock.currentTimeMillis
    const lines: Array<string> = []
    for (const short of yield* shortSteps(projectId, steps)) {
      const who = whoWords(yield* limits.named(short.agentId, short.model))
      const room: Room = { ...short, accountId: '' }
      lines.push(`${who} has ${roomWords(room, now)}. ${thenWords(short)}`)
    }
    return lines.length === 0
      ? ''
      : ` Short of usage: ${lines.join(' ')} Its card says so too. Tell the person, and ask whether to keep it or choose another model.`
  })
