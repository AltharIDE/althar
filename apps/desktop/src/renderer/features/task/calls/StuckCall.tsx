import type { AgentStatus, AttentionRequest, StuckStep } from '@althar/contracts'
import { inOrder } from '@althar/ui/lib'
import { Code, type ModelInfo } from '@althar/ui/primitives'
import { Stuck, type StuckAttempt, type StuckWay } from '@althar/ui/thread'
import { words } from '@althar/words'
import { Fragment, type ReactNode, useMemo, useState } from 'react'

import type { StuckAnswer } from '../../../data/client'
import { useAgentsOff, useModels } from '../../../data/models'
import { canPick } from '../../../shared/models/agents'
import { ModelsBrowser } from '../../../shared/models/ModelChoice'
import { catalogOf, defaultPins, handOnChoice, handOnModels, infoOf, useModelPrefs, withoutModel } from '../../../shared/models/models'
import { useModelNames, useProviderNames } from '../../../shared/models/modelNames'
import { device } from '../../../shared/words/device'
import { clock } from '../../../shared/words/time'
import { saysMore } from '../../../shared/thread/WayOut'
import { LimitCall } from './LimitCall'
import { useWorkspaceName } from '../../../shared/words/workspaceName'

/*
 * A step of the task's plan that needs the person (docs/architecture/05):
 * what went wrong, what Althar tried, and only the ways on that fit it
 * (`waysOn`). The lead is told what to do only where its own work went
 * wrong; where Althar, the agent's service or its session failed, the step
 * starts again on its agent, first (ADR-060). Every step can be handed to
 * another model or abandoned; a review is run again, on its reviewer or
 * another model, or gone on without, and never told; the pull request, which
 * Althar opens itself, is tried again or gone on without. Any model of any
 * agent could take a step over, picked in a menu of the person's pins, or
 * among all of them: only the one whose failure it was is left out.
 */

type Why = StuckStep['why']

/** What a card offers, the way to take first, and what puts it right elsewhere, where something does. */
interface Ways {
  readonly ways: ReadonlyArray<StuckWay>
  readonly primary: StuckWay
  readonly fix?: 'signIn' | 'install' | 'connect' | 'coordinator' | 'hosts'
}

/** The lead's work went wrong: told what to do instead, first. */
const tellFirst: Ways = { ways: ['tell', 'retry', 'abandon'], primary: 'tell' }
/** Althar, the service or the session failed, not the work: started again, first. */
const againFirst: Ways = { ways: ['again', 'retry', 'abandon'], primary: 'again' }
/** What stops its agent on this computer: put right, then tried again. */
const localWays: Ways = { ways: ['again', 'abandon'], primary: 'again' }
/** The reviewer's own trouble: another reviewer, first. */
const anotherFirst: Ways = { ways: ['retry', 'again', 'abandon'], primary: 'retry' }

/**
 * Each reason's ways on, for the lead's steps (Implement, Settle) and for a
 * review; the pull request has its own (`publishWays`). The one place that
 * decides them: the pull request's table says why each.
 */
export const waysOn: Record<Why, { readonly lead: Ways; readonly review: Ways }> = {
  no_report: { lead: tellFirst, review: anotherFirst },
  session_ended: { lead: againFirst, review: againFirst },
  transient: { lead: againFirst, review: againFirst },
  failed_to_start: { lead: againFirst, review: againFirst },
  restarted: { lead: againFirst, review: againFirst },
  // Out of rounds with changes no review has seen: reviewed again, or accepted as it is.
  round_limit: { lead: tellFirst, review: againFirst },
  not_connected: { lead: againFirst, review: againFirst },
  // Telling it anything would hit the same limit: handed on, or tried once it is back.
  usage_limit: { lead: anotherFirst, review: anotherFirst },
  stalled: { lead: tellFirst, review: anotherFirst },
  looping: { lead: tellFirst, review: anotherFirst },
  // Long at it, it may simply carry on; or be told, handed on, or stopped.
  over_budget: { lead: { ways: ['again', 'tell', 'retry', 'abandon'], primary: 'again' }, review: anotherFirst },
  refused: { lead: tellFirst, review: anotherFirst },
  // Signed in again in Settings first, then tried again.
  signed_out: { lead: { ...againFirst, fix: 'signIn' }, review: { ...againFirst, fix: 'signIn' } },
  sign_in_ended: { lead: { ...againFirst, fix: 'signIn' }, review: { ...againFirst, fix: 'signIn' } },
  // Installed in Settings first, then tried again; or handed to an agent that is here.
  not_installed: { lead: { ...againFirst, fix: 'install' }, review: { ...anotherFirst, fix: 'install' } },
  // The lead stopped to wait for the person's answer: they give it, and it starts again.
  waiting_on_person: { lead: { ways: ['tell'], primary: 'tell' }, review: { ways: ['tell'], primary: 'tell' } },
  // Something on this computer stops its agent, which no retry or other model helps (DEV-285): the coordinator puts it right,
  // first; or the person does, and tries again, or stops.
  local_cause: { lead: { ...localWays, fix: 'coordinator' }, review: { ...localWays, fix: 'coordinator' } },
  // Only the pull request's own push is refused so (`publishWays`); a lead's step never is.
  push_refused: { lead: againFirst, review: againFirst },
}

/**
 * The pull request, which Althar opens itself: tried again as it was, or gone on without; its host connected first, where
 * it isn't, and its connection changed first where the host refused its sign-in, as trying again before can't help.
 */
export const publishWays = (why: Why): Ways =>
  why === 'not_connected'
    ? { ways: ['again', 'abandon'], primary: 'again', fix: 'connect' }
    : why === 'push_refused'
      ? { ways: ['again', 'abandon'], primary: 'again', fix: 'hosts' }
      : { ways: ['again', 'abandon'], primary: 'again' }

/** The ways on a stuck step's card offers. */
export const waysFor = (stuck: StuckStep): Ways =>
  stuck.step === 'publish' ? publishWays(stuck.why) : waysOn[stuck.why][stuck.step === 'review' ? 'review' : 'lead']

export const text = {
  ...words.app.task.stuck,
  /** `where` is the computer the agent runs on, by the window's name for it: this Mac, or the workspace's. */
  what: (stuck: StuckStep, agent: string, where: string = device.this): string =>
    words.app.task.stuck.what(stuck, agent, where, stuck.limit?.resetsAt == null ? null : clock(stuck.limit.resetsAt)),
  /** What stops its agent on this computer, with the path in it as code (DEV-285). */
  local: (stuck: StuckStep, agent: string): ReactNode => {
    const parts = (stuck.detail ?? '').split('`')
    return inOrder(
      words.app.task.stuck.local(
        agent,
        <Fragment key="reason">{parts.map((part, at) => (at % 2 === 1 ? <Code key={at}>{part}</Code> : part))}</Fragment>,
      ),
    )
  },
  tried: (agent: string): Record<NonNullable<StuckStep['tried']>[number], { what: string; result: string }> =>
    words.app.task.stuck.tried(agent),
  /** Its service tried again after growing pauses (ADR-060): one line for all the tries. */
  waited: { ...words.app.task.stuck.waited, tries: 3 },
}

interface StuckCallProps {
  request: AttentionRequest
  stuck: StuckStep
  agents: ReadonlyArray<AgentStatus>
  agentName: (id: string | null) => string
  /** Answers it; false where it didn't go through, and the card starts afresh, answerable again. */
  onAnswer: (attentionId: string, answer: StuckAnswer) => void | Promise<boolean>
  /** Report a problem about this step, with its task: Report this. Without it, none. */
  onReport?: (step: string) => void
  /** Opens Settings at an agent's sign-in, for a step whose agent is signed out or whose sign-in ended: Sign in again. */
  onSignIn?: (agentId: string) => void
  /** Opens the agent's tab in Settings, where it is installed, for a step whose agent isn't: Install. */
  onInstall?: (agentId: string) => void
  /** Opens the code hosts in Settings, for a pull request whose host isn't connected (Connect), or refused its sign-in. */
  onConnect?: () => void
  /** Asks the coordinator to fix what stops its agent on this computer: Let the coordinator fix it. */
  onFixWithCoordinator?: (attentionId: string) => void | Promise<boolean>
  /**
   * The worker the task runs on, by its name, and opening its sheet in Settings › Computers: where its lead's agent
   * couldn't start there, signed out or isn't there, what puts it right is on that sheet, not this computer's Settings.
   */
  worker?: { readonly name: string; readonly onOpen: () => void } | undefined
}

/** What stops a lead's agent on the computer it runs on: on a worker, put right on that worker's sheet. */
const onTheComputer: ReadonlyArray<Why> = ['failed_to_start', 'signed_out', 'sign_in_ended', 'not_installed']

/**
 * A stuck step's card, started afresh when an answer doesn't go through: the
 * kit's card shows an answer once given, the runtime only once it took it.
 * What the person told its lead is there again to send.
 */
export function StuckCall({ onAnswer, ...props }: StuckCallProps) {
  const [round, setRound] = useState(0)
  const [unsent, setUnsent] = useState<string | undefined>(undefined)
  const send = (attentionId: string, answer: StuckAnswer) =>
    void Promise.resolve(onAnswer(attentionId, answer)).then((through) => {
      if (through !== false) return
      setUnsent(answer.kind === 'tell' ? answer.note : undefined)
      setRound((now) => now + 1)
    })
  // oxlint-disable-next-line althar/press-at-once -- The kit's card shows the answer from the press; the answer only starts it afresh where it didn't go through.
  return <StuckCard key={round} {...props} unsent={unsent} onAnswer={send} />
}

/** Failures that are one model's or its provider's: its agent's other models could go on. */
const ofTheModel: ReadonlyArray<StuckStep['why']> = ['signed_out', 'usage_limit', 'transient']

/**
 * Handing a step on to a model: a menu of the best bet, then the person's
 * pins, and every model of every agent that can be picked in the browser.
 * The one that failed is left out where the failure was its own or its
 * provider's (signed out, out of usage, its service failing); where the
 * agent couldn't start, its models stay, last. The best bet is another
 * maker's model. The step keeps its effort where the agent it goes to
 * offers it, else runs on the person's default for the model.
 */
const useHandOn = (
  attentionId: string,
  stuck: StuckStep,
  agents: ReadonlyArray<AgentStatus>,
  onAnswer: (attentionId: string, answer: StuckAnswer) => void,
) => {
  const known = useModels()
  const prefs = useModelPrefs()
  const [browsing, setBrowsing] = useState<((model: ModelInfo) => void) | null>(null)
  const pickable = useMemo(() => agents.filter(canPick), [agents])
  const catalog = useMemo(() => catalogOf(known ?? [], pickable), [known, pickable])
  const failed = stuck.agentId === null ? null : infoOf(catalog, { agentId: stuck.agentId, model: stuck.model ?? null })
  const without = failed !== null && ofTheModel.includes(stuck.why) ? failed.id : null
  if (stuck.step === 'publish') return {}
  const left = withoutModel(catalog, without)
  if (left.models.length === 0) return {}
  const models = handOnModels(left, prefs.pins ?? defaultPins(left), {
    failed,
    avoidAgent: stuck.why === 'failed_to_start' ? stuck.agentId : null,
  })
  const handTo = (info: ModelInfo) => {
    const choice = handOnChoice(left, info.id, { agentId: stuck.agentId, effort: stuck.effort ?? null })
    onAnswer(attentionId, {
      kind: 'retry',
      agentId: choice.agentId,
      ...(choice.model === null ? {} : { model: choice.model }),
      ...(choice.effort === null ? {} : { effort: choice.effort }),
    })
  }
  return {
    handOn: {
      models,
      onHandOn: handTo,
      onBrowse: (take: (model: ModelInfo) => void) => setBrowsing(() => take),
      count: left.models.length,
    },
    browser: browsing !== null && (
      <ModelsBrowser
        agents={pickable}
        without={without}
        value=""
        onPick={(picked) => {
          setBrowsing(null)
          browsing(picked)
        }}
        onClose={() => setBrowsing(null)}
      />
    ),
  }
}

function StuckCard({
  request,
  stuck,
  agents,
  agentName,
  onAnswer,
  onReport,
  onSignIn,
  onInstall,
  onConnect,
  onFixWithCoordinator,
  worker,
  unsent,
}: Omit<StuckCallProps, 'onAnswer'> & {
  onAnswer: (attentionId: string, answer: StuckAnswer) => void
  /** What the person told its lead, where it didn't go through. */
  unsent: string | undefined
}) {
  const named = useModelNames()
  // Asked at once on the press, the card saying so before the runtime does (DEV-285).
  const [asking, setAsking] = useState(false)
  const asked = asking || stuck.cause?.askedAt !== undefined
  const providerName = useProviderNames()
  const { name: workspaceName } = useWorkspaceName()
  // A lead runs on its worker; a review and the pull request, always on the home.
  const onAWorker = worker !== undefined && stuck.step !== 'review' && stuck.step !== 'publish'
  const where = onAWorker ? worker.name : workspaceName
  const off = useAgentsOff()
  const agent = agentName(stuck.agentId) || text.theAgent
  // A provider within the agent refused it: said by its name and the model's, and signed in to by its name.
  const provider =
    stuck.why === 'signed_out' && stuck.provider !== undefined && stuck.model !== undefined
      ? providerName(stuck.agentId, stuck.model, stuck.provider)
      : undefined
  // The agent's own words under it, where they say more than the headline; or, for a local cause, that the coordinator has it.
  const said =
    stuck.why === 'signed_out' && saysMore('signed_out', stuck.detail)
      ? stuck.detail
      : stuck.why === 'local_cause' && asked
        ? text.coordinator.asked
        : undefined
  const { handOn, browser } = useHandOn(request.id, stuck, agents, onAnswer)
  // A usage limit that says who could take over asks with them; one raised before it did asks as any stuck step.
  if (stuck.why === 'usage_limit' && stuck.limit !== undefined)
    return (
      <LimitCall
        request={request}
        step={stuck.step}
        agentId={stuck.agentId}
        limit={stuck.limit}
        agents={agents}
        agentName={agentName}
        onAnswer={onAnswer}
      />
    )
  const tried: ReadonlyArray<StuckAttempt> =
    stuck.why === 'no_report'
      ? [
          { id: 'reminded', ...text.reminded },
          // Handed on by Althar after the first agent missed too, so the card's agent is the second.
          ...(stuck.tried?.includes('handed_on') === true ? [{ id: 'handed_on', ...text.tried(agent).handed_on }] : []),
        ]
      : stuck.why === 'transient'
        ? [{ id: 'waited', what: text.waited.what, result: text.waited.result }]
        : (stuck.tried ?? []).map((each) => ({ id: each, ...text.tried(agent)[each] }))
  const review = stuck.step === 'review'
  const { ways, primary, fix } = waysFor(stuck)
  const offers = (way: StuckWay) => ways.includes(way)
  const out = stuck.why === 'usage_limit'
  const fixing =
    onAWorker && onTheComputer.includes(stuck.why)
      ? { fix: { label: text.fix.worker(worker.name), onFix: worker.onOpen } }
      : fix === 'signIn' && stuck.agentId !== null && !off.has(stuck.agentId) && onSignIn !== undefined
        ? {
            fix: {
              label: provider === undefined ? text.fix.signIn : text.fix.provider(provider),
              onFix: () => onSignIn(stuck.agentId ?? ''),
            },
          }
        : fix === 'install' && stuck.agentId !== null && onInstall !== undefined
          ? { fix: { label: text.fix.install, onFix: () => onInstall(stuck.agentId ?? '') } }
          : fix === 'connect' && onConnect !== undefined
            ? { fix: { label: text.fix.connect, onFix: onConnect } }
            : fix === 'coordinator' && onFixWithCoordinator !== undefined && !asked
              ? {
                  fix: {
                    label: text.coordinator.fix,
                    onFix: () => {
                      setAsking(true)
                      // Offered again where it didn't go through: the coordinator wasn't asked.
                      void Promise.resolve(onFixWithCoordinator(request.id)).then(
                        (through) => through === false && setAsking(false),
                        () => setAsking(false),
                      )
                    },
                  },
                }
              : fix === 'hosts' && onConnect !== undefined
                ? { fix: { label: text.fix.hosts, onFix: onConnect } }
                : {}
  const reporting = (step: string) => (onReport === undefined ? {} : { onReport: () => onReport(step) })
  // Opening the pull request is Althar's own step: tried again as it was, or gone on without.
  if (stuck.step === 'publish')
    return (
      <Stuck
        step={text.step.publish}
        what={stuck.why === 'not_connected' ? text.what(stuck, agent, where) : text.publishing(stuck)}
        tried={[]}
        onAgain={() => onAnswer(request.id, { kind: 'retry', agentId: 'althar' })}
        primary={primary}
        {...fixing}
        onAbandon={() => onAnswer(request.id, { kind: 'abandon' })}
        {...reporting(text.step.publish)}
        text={stuck.queued === true ? { ...text.publish, ...text.outOfQueue } : text.publish}
      />
    )
  // Started again, let carry on, or tried once back, a lead's agent says so in its own words; any other tries again.
  const again = review ? undefined : out ? text.out : (text.again as Partial<Record<Why, typeof text.out>>)[stuck.why]
  const lastRound = stuck.why === 'round_limit'
  const waiting = stuck.why === 'waiting_on_person'
  const own = waiting
    ? text.waiting
    : again !== undefined
      ? { again: again.again(agent), tryingAgain: again.tryingAgain(agent) }
      : review
        ? {
            again: text.review.again,
            tryingAgain: text.review.tryingAgain,
            retry: text.review.retry,
            retryLabel: text.review.retryLabel,
            retried: text.review.retried,
            abandon: lastRound ? text.review.accept : text.review.skip,
            abandoned: lastRound ? text.review.accepted : text.review.skipped,
          }
        : undefined
  return (
    <>
      <Stuck
        step={text.step[stuck.step]}
        what={
          stuck.why === 'local_cause'
            ? text.local(stuck, agent)
            : provider === undefined || stuck.model === undefined
              ? text.what(stuck, agent, where)
              : text.refused(provider, named(stuck.agentId, stuck.model).name)
        }
        {...(said === undefined ? {} : { said })}
        tried={tried}
        {...(stuck.why === 'transient' ? { tries: text.waited.tries } : {})}
        {...(offers('retry') && handOn !== undefined ? { handOn } : {})}
        {...(unsent === undefined ? {} : { unsent })}
        memory={`stuck:${request.id}`}
        {...(offers('tell') ? { onTell: (note: string) => onAnswer(request.id, { kind: 'tell', note }) } : {})}
        {...(offers('again') && stuck.agentId !== null
          ? { onAgain: () => onAnswer(request.id, { kind: 'retry', agentId: stuck.agentId ?? '' }) }
          : {})}
        primary={primary}
        {...fixing}
        {...(offers('abandon') ? { onAbandon: () => onAnswer(request.id, { kind: 'abandon' }) } : {})}
        {...reporting(text.step[stuck.step])}
        {...(own === undefined ? {} : { text: own })}
      />
      {browser}
    </>
  )
}
