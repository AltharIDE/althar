import { createHash } from 'node:crypto'

import type { Cause } from 'effect'

import { summarize } from '../../store/words/words'
import { type PickedLead, type StuckAnswer, type StuckInfo, waitingOf } from './runRecords'

/*
 * What the person answered a step's call with, while the step waits for its
 * place: kept with the step until its agent has started with it, so a start
 * that fails, or Althar stopping, loses neither their words nor who they
 * picked.
 */

type Carried = Exclude<StuckAnswer, { readonly kind: 'wait' }>

/** The answer a step waits for its place with, or was let into it with and hasn't started on yet; none where it holds none. */
export const answerKept = (output: string | null) => {
  const { place, since } = waitingOf(output, '')
  return place.how === 'answered' || place.how === 'handed' ? { place, since } : undefined
}

/** The command such an answer is told by: the same each time, so words told as Althar stopped, or as a start failed, are said once. */
export const answerCommand = (attemptId: string, since: string) =>
  `cmd_${createHash('sha256').update(`answered\u0000${attemptId}\u0000${since}`).digest('hex').slice(0, 32)}`

/** The answer on what was picked before it, where the agent picked then couldn't start and is tried again with nothing else said. */
export const asPicked = (info: StuckInfo, answer: Carried): Carried => {
  const { picked } = info
  if (answer.kind !== 'retry' || picked === undefined || picked.agentId !== answer.agentId) return answer
  const accountId = answer.accountId ?? picked.accountId
  const model = answer.model ?? picked.model
  // How hard it thinks was picked for that model.
  const effort = answer.effort ?? (answer.model === undefined ? picked.effort : null)
  return {
    kind: 'retry',
    agentId: answer.agentId,
    ...(accountId === undefined ? {} : { accountId }),
    ...(model === null ? {} : { model }),
    ...(effort === null ? {} : { effort }),
  }
}

/**
 * An answer and the call it answers, without an account picked that is gone: removed since, it leads nothing any more, and its
 * agent goes on another of its own. `there` has those that aren't.
 */
export const onAccountsThere = (
  info: StuckInfo,
  answer: Carried,
  there: ReadonlySet<string>,
): { readonly info: StuckInfo; readonly answer: Carried } => {
  const gone = (accountId: string | undefined) => accountId !== undefined && !there.has(accountId)
  const without = <A extends { readonly accountId?: string | undefined }>(picked: A) => {
    const { accountId: _account, ...rest } = picked
    return rest
  }
  return {
    info: info.picked !== undefined && gone(info.picked.accountId) ? { ...info, picked: without(info.picked) } : info,
    answer: answer.kind === 'retry' && gone(answer.accountId) ? without(answer) : answer,
  }
}

/** Who an answer picks for the step, or left picked. */
export const pickedBy = (info: StuckInfo, answered: Carried): PickedLead | undefined => {
  const answer = asPicked(info, answered)
  if (answer.kind !== 'retry') return info.picked
  return {
    agentId: answer.agentId,
    model: answer.model ?? null,
    effort: answer.effort ?? null,
    ...(answer.accountId === undefined ? {} : { accountId: answer.accountId }),
  }
}

/**
 * What the person is asked where the step they answered for didn't start: of
 * the agent that was to, and what they picked for it, rather than of the one
 * the last call was about.
 */
export const askedAgain = (
  info: StuckInfo,
  answer: Carried,
  asked: { readonly why: 'failed_to_start' | 'restarted'; readonly detail: string | null },
): StuckInfo => {
  const picked = pickedBy(info, answer)
  if (picked === undefined) return { ...info, ...asked }
  const same = picked.agentId === info.agentId
  const said = picked.model !== null || picked.effort !== null || picked.accountId !== undefined
  return {
    ...(same ? info : { step: info.step, round: info.round, open: info.open }),
    ...asked,
    agentId: picked.agentId,
    ...(picked.model === null ? {} : { model: picked.model }),
    ...(picked.effort === null ? {} : { effort: picked.effort }),
    ...(same && !said ? {} : { picked }),
  }
}

/** As `askedAgain`, where its agent couldn't start. */
export const couldNotStart = (info: StuckInfo, answer: Carried, cause: Cause.Cause<unknown>) =>
  askedAgain(info, answer, { why: 'failed_to_start', detail: summarize(cause) || null })
