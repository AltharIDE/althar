import { useEffect } from 'react'

import type { AgentStatus, AttentionRequest, HeldForLimit, LimitCall as Limit, StuckStep } from '@althar/contracts'
import { RateLimit, type RateLimitOption } from '@althar/ui/thread'
import { words } from '@althar/words'

import type { StuckAnswer } from '../../../data/client'
import { keys } from '../../../data/reads'
import { useServices } from '../../../data/Services'
import { type NameModel, useModelNames } from '../../../shared/models/modelNames'
import { viaOf } from '../../../shared/models/models'
import { clock } from '../../../shared/words/time'
import { text as stuckText } from './StuckCall'

/*
 * A step a usage limit stopped, where the project asks or the agent didn't
 * say when it resets (ADR-013): whose limit, on which step, and until when,
 * the models that could take the step over, and waiting for the reset, or
 * trying the agent again where the reset isn't known; a review can be
 * skipped. A step held for the reset on its own, as the project waits or
 * nothing else was free, offers the same as a way on rather than an ask
 * (`HeldLimit`). The runtime names every account that could, as they stood;
 * which are free is read here, from the accounts as they stand now, read
 * again as the call shows, since the window otherwise keeps what it first
 * read of them. One out of usage is marked, and one signed out isn't offered.
 */

type Step = StuckStep['step']

export const limitText = words.app.task.limit

/** Whose limit it is: the agent, with the account where it has several, as the thread says it. */
export const limitedOf = (agents: ReadonlyArray<AgentStatus>, agentName: string, accountId: string | null) => {
  const accounts = agents.find((agent) => agent.accounts.some((account) => account.id === accountId))?.accounts ?? []
  const account = accounts.find((each) => each.id === accountId)
  return account === undefined || accounts.length < 2 ? agentName : limitText.account(agentName, account.name)
}

/**
 * The accounts that could take the step over, as they stand now: those
 * signed in, each as the model it would run, how it is reached, and what is
 * in the way: out of usage until a time, or paid per use.
 */
export const limitOptionsOf = (
  limit: Limit,
  agents: ReadonlyArray<AgentStatus>,
  named: NameModel,
  now: Date = new Date(),
): ReadonlyArray<RateLimitOption & { readonly choice: Limit['choices'][number]; readonly back?: string }> =>
  limit.choices.flatMap((choice) => {
    const agent = agents.find((each) => each.id === choice.agentId)
    const account = agent?.accounts.find((each) => each.id === choice.accountId)
    if (agent === undefined || account === undefined || account.signIn === 'signed_out') return []
    const several = agent.accounts.length > 1
    const model = named(choice.agentId, choice.model, several ? account.name : null)
    const whole = account.outUntil !== null && Date.parse(account.outUntil) > now.getTime() ? account.outUntil : null
    // One provider of the agent's may be out, which stops the model picked though the account's others go on.
    const stopped = account.quotasOut?.find(
      (quota) =>
        (quota.resetsAt === null || Date.parse(quota.resetsAt) > now.getTime()) &&
        (quota.models === null || (choice.model !== null && quota.models.includes(choice.model))),
    )
    const out = stopped?.resetsAt ?? whole
    const unknown = stopped === undefined ? whole !== null && account.outResetUnknown === true : stopped.resetsAt === null
    const busy = out !== null || unknown
    const note = [
      model.via ?? viaOf(agent.name, several ? account.name : null),
      unknown ? limitText.outUnknown : out !== null ? limitText.out(clock(out, now)) : account.paidBy === 'key' ? limitText.perUse : null,
    ]
    return [
      {
        id: `${choice.agentId}:${choice.accountId}`,
        model,
        note: note.filter((part) => part !== null).join(' · '),
        ...(busy ? { busy: true } : {}),
        ...(out === null ? {} : { back: out }),
        choice,
      },
    ]
  })

/** Reads the accounts again as a card about a limit shows, and once the soonest of those out is back, so it can be picked. */
const useFreshOptions = (limit: Limit, agents: ReadonlyArray<AgentStatus>, shown: string) => {
  const { cache } = useServices()
  // The accounts as they are now: one may have run out since the window read them, the one this call is about included.
  useEffect(() => void cache.invalidateQueries({ queryKey: keys.status }), [cache, shown])
  const named = useModelNames()
  const options = limitOptionsOf(limit, agents, named)
  // One out of usage is back at its reset: read them again then, a second after, so it can be picked.
  const back = options.reduce<number | null>((soonest, option) => {
    if (option.back === undefined) return soonest
    const at = Date.parse(option.back)
    return soonest === null ? at : Math.min(soonest, at)
  }, null)
  useEffect(() => {
    if (back === null) return
    // A timer can't wait longer than about 24 days; one that would is set again then.
    const timer = setTimeout(
      () => void cache.invalidateQueries({ queryKey: keys.status }),
      Math.min(Math.max(0, back - Date.now()) + 1000, 2 ** 31 - 1),
    )
    return () => clearTimeout(timer)
  }, [cache, back])
  return options
}

/** The account a choice picked would hand the step to, as the runtime takes it. */
const handedTo = (picked: Limit['choices'][number]) => ({
  agentId: picked.agentId,
  accountId: picked.accountId,
  ...(picked.model === null ? {} : { model: picked.model }),
})

export function LimitCall({
  request,
  step,
  agentId,
  limit,
  agents,
  agentName,
  onAnswer,
}: {
  request: AttentionRequest
  /** The step it stopped. */
  step: Step
  /** The agent whose account reached the limit. */
  agentId: string | null
  limit: Limit
  agents: ReadonlyArray<AgentStatus>
  agentName: (id: string | null) => string
  onAnswer: (attentionId: string, answer: StuckAnswer) => void
}) {
  const options = useFreshOptions(limit, agents, request.id)
  const resets = limit.resetsAt === null ? null : clock(limit.resetsAt)
  const tries = limit.triesAt === undefined ? null : clock(limit.triesAt)
  return (
    <RateLimit
      runtime={limitedOf(agents, agentName(agentId) || limitText.theAgent, limit.accountId)}
      resets={resets}
      step={stuckText.step[step]}
      text={{ what: (runtime, at) => limitText.what(runtime, at, limit.left, tries) }}
      options={options}
      onSwap={(id) => {
        const picked = options.find((option) => option.id === id)?.choice
        if (picked === undefined) return
        onAnswer(request.id, { kind: 'retry', ...handedTo(picked) })
      }}
      {...(resets === null
        ? agentId === null
          ? {}
          : { onAgain: () => onAnswer(request.id, { kind: 'retry', agentId }) }
        : { onWait: () => onAnswer(request.id, { kind: 'wait' }) })}
      // A review can be gone on without, as any stuck review can.
      {...(step === 'review' ? { onSkip: () => onAnswer(request.id, { kind: 'abandon' }) } : {})}
    />
  )
}

/**
 * Who could take over a held step, where its hold didn't keep them, as one
 * held before Althar kept those: every account of every agent but the one
 * out, on its own model.
 */
const choicesOf = (waits: HeldForLimit, agents: ReadonlyArray<AgentStatus>): Limit['choices'] =>
  waits.choices ??
  agents.flatMap((agent) =>
    agent.accounts
      .filter((account) => account.id !== waits.accountId && !(waits.accountId == null && agent.id === waits.agentId))
      .map((account) => ({ agentId: agent.id, accountId: account.id, model: null })),
  )

/**
 * A step held for a usage limit, waiting for the reset on its own: whose
 * limit, on which step, why it waits and until when, and, since nothing
 * waits on the person, in ink, the models that could carry it on now, keeping
 * it waiting, and, for a review, skipping it. Kept waiting, it folds.
 */
export function HeldLimit({
  waits,
  step,
  agents,
  agentName,
  onHandOver,
  onSkip,
}: {
  waits: HeldForLimit
  /** The step held. */
  step: Step
  agents: ReadonlyArray<AgentStatus>
  agentName: (id: string | null) => string
  /** Hands the step to the agent, account and model picked. */
  onHandOver: (to: ReturnType<typeof handedTo>) => void
  /** Goes on without the review. Only for a review. */
  onSkip?: () => void
}) {
  const limit: Limit = { accountId: waits.accountId ?? null, resetsAt: waits.until, choices: choicesOf(waits, agents) }
  const options = useFreshOptions(limit, agents, `${waits.agentId}:${waits.until}`)
  const at = clock(waits.until)
  return (
    <RateLimit
      held
      runtime={limitedOf(agents, agentName(waits.agentId) || limitText.theAgent, limit.accountId)}
      resets={at}
      step={stuckText.step[step]}
      text={{
        what: (runtime) => limitText.held(runtime, at, waits.left, waits.resetUnknown),
      }}
      options={options}
      onSwap={(id) => {
        const picked = options.find((option) => option.id === id)?.choice
        if (picked !== undefined) onHandOver(handedTo(picked))
      }}
      // It waits already: keeping it so only folds the card.
      onWait={() => {}}
      {...(step === 'review' && onSkip !== undefined ? { onSkip } : {})}
    />
  )
}
