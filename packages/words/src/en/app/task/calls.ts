/* The calls a task asks of the person: a stuck step, a usage limit, a permission, a move (features/task/calls). */

import { formats } from '../../../formats'

const { number } = formats('en-GB')

type Step = 'implement' | 'review' | 'settle' | 'publish'

/** A stuck step, as far as its card's sentences read it (contracts' StuckStep). */
interface Stuck {
  readonly why:
    | 'no_report'
    | 'session_ended'
    | 'failed_to_start'
    | 'restarted'
    | 'round_limit'
    | 'not_connected'
    | 'usage_limit'
    | 'stalled'
    | 'looping'
    | 'over_budget'
    | 'refused'
    | 'transient'
    | 'signed_out'
    | 'sign_in_ended'
    | 'not_installed'
    | 'waiting_on_person'
    | 'local_cause'
    | 'push_refused'
  readonly detail: string | null
  readonly service?: string | undefined
  readonly round: number
  readonly open: number
  readonly limit?: { readonly left?: number | undefined } | undefined
  readonly queued?: boolean | undefined
  readonly into?: string | undefined
}

/** Out of usage where nothing said until when: Althar tries it by itself now and then. */
const noReset = (agent: string, at: string) => `${agent} is out of usage, with no reset time given. It's tried again at ${at}.`

/**
 * A usage limit's call: whose limit, and until when, the same wherever the call shows; its options are the ways on.
 * `left`, asked before the step started, its agent nearly out: what it has left.
 */
const limit = {
  what: (agent: string, resets: string | null, left?: number, tries: string | null = null) =>
    left !== undefined
      ? `Waiting for ${agent}.`
      : resets === null
        ? tries === null
          ? `${agent} is out of usage.`
          : noReset(agent, tries)
        : `${agent} is out of usage until ${resets}.`,
  /** Held for the reset on its own: whose limit, and until when. */
  held: (agent: string, at: string, left?: number, unknown = false) =>
    unknown ? noReset(agent, at) : left === undefined ? `${agent} is out of usage until ${at}.` : `Waiting for ${agent} until ${at}.`,
  out: (at: string) => `out until ${at}`,
  /** Out, where nothing said when it resets. */
  outUnknown: 'out, no reset time given',
  perUse: 'paid per use',
  /** Whose limit it is, where its agent has several accounts. */
  account: (agent: string, account: string) => `${agent} (${account})`,
  /** The agent, where its name isn't known. */
  theAgent: 'The agent',
}

/** Althar crashed on the step twice in a row; quitting or restarting it never pauses a step. */
const crashed = 'Althar stopped unexpectedly twice while this step ran.'

/** How many rounds of review the task ran, not today's setting; its last settle changed code no review has seen. */
const reviewed = (rounds: number): string =>
  `Reviewed ${rounds <= 1 ? 'once' : rounds === 2 ? 'twice' : `${number(rounds)} times`}; the last fixes weren't reviewed.`

/** A stuck step's card. */
const stuck = {
  step: { implement: 'Implement', review: 'Review', settle: 'Settle', publish: 'Pull request' } satisfies Record<Step, string>,
  /**
   * What went wrong, in a few words: the buttons under it are the ways on. `where` is the computer the agent runs on, by
   * the window's name for it (this Mac, or the workspace's); `resets` is when a usage limit resets, as a time of day.
   */
  what: (stuck: Stuck, agent: string, where: string, resets: string | null): string => {
    switch (stuck.why) {
      case 'no_report':
        // What it last did, where Althar could tell: a refused call and why, how its turn ended, its last words (DEV-311).
        return `${agent} stopped without saying whether the step is done.${stuck.detail === null ? '' : ` ${stuck.detail}`}`
      case 'session_ended':
        return stuck.detail === null ? `${agent} closed before finishing the step.` : `${stuck.detail} It waits for you to start it again.`
      case 'transient':
        return `${stuck.service ?? agent}'s service kept failing.`
      case 'failed_to_start':
        return `${agent} couldn't start.${stuck.detail === null ? '' : ` ${stuck.detail}`}`
      case 'restarted':
        return crashed
      case 'round_limit':
        return `${reviewed(stuck.round)}${stuck.open === 0 ? '' : stuck.open === 1 ? ' 1 finding open.' : ` ${number(stuck.open)} findings open.`}`
      case 'not_connected':
        return "Althar isn't connected to this repository's host."
      case 'usage_limit':
        return limit.what(agent, resets, stuck.limit?.left)
      case 'stalled':
        return `${agent} has gone quiet.`
      case 'looping':
        return `${agent} keeps getting the same result.`
      case 'over_budget':
        return `${agent} has worked on this step for ${stuck.detail ?? 'a long time'}.`
      case 'refused':
        return `${agent} refused to go on.`
      case 'signed_out':
        return `${agent} is signed out.`
      case 'sign_in_ended':
        return `${agent}'s sign-in has ended.`
      case 'not_installed':
        return `${agent} isn't installed, or isn't on ${where}'s PATH.`
      case 'waiting_on_person':
        return stuck.detail ?? 'It needs your answer before it can go on.'
      case 'local_cause':
        return `${agent} can't start: ${stuck.detail ?? 'something on this computer is in its way.'}`
      case 'push_refused':
        return stuck.detail ?? "The code host refused Althar's sign-in for the push."
    }
  },
  /** What stops its agent on this computer, before the reason with its path as code (DEV-285). */
  local: <T>(agent: string, reason: T) => [`${agent} can't start: `, reason],
  coordinator: {
    fix: 'Let the coordinator fix it',
    asked: 'The coordinator is looking into it. This step goes on by itself once the cause is gone.',
  },
  reviewed,
  /** One provider within the agent refused its sign-in, not the agent: which, and for which model. */
  refused: (provider: string, model: string): string => `${provider} refused the sign-in for ${model}.`,
  /** What Althar did before it asked. */
  tried: (agent: string) => ({
    carried_on: { what: 'Told it to carry on', result: 'it stopped again' },
    restarted: { what: `Started ${agent} again from the start`, result: 'it stopped again' },
    redirected: { what: 'Told it to try another way', result: 'it did the same again' },
    handed_on: { what: 'Handed it to another model', result: 'that one stopped without a report too' },
  }),
  crashed,
  /** The agent, where its name isn't known. */
  theAgent: 'The agent',
  /** Tried again on the same agent: started again where Althar or its session stopped it, or let go on where it ran long. */
  again: {
    session_ended: { again: (agent: string) => `Start ${agent} again`, tryingAgain: (agent: string) => `Starting ${agent} again` },
    over_budget: { again: (agent: string) => `Let ${agent} carry on`, tryingAgain: (agent: string) => `${agent} carries on` },
    restarted: { again: (agent: string) => `Start ${agent} again`, tryingAgain: (agent: string) => `Starting ${agent} again` },
  },
  /** What puts it right elsewhere: the agent's sign-in, or the repository's host, in Settings; on a worker, its sheet. */
  fix: {
    signIn: 'Sign in again',
    install: 'Install',
    provider: (provider: string) => `Sign in to ${provider}`,
    connect: 'Connect',
    hosts: 'Open code hosts',
    worker: (name: string) => `Open ${name}`,
  },
  /** For the pull request, which Althar opens itself: what went wrong. */
  publishing: (stuck: Stuck): string =>
    stuck.why === 'restarted'
      ? crashed
      : // Held by its merge queue, its own words say it whole, naming the pull request.
        stuck.queued === true && stuck.detail !== null
        ? stuck.detail
        : `${stuck.into === undefined ? "Couldn't open the pull request." : `Couldn't push to ${stuck.into}.`}${stuck.detail === null ? '' : ` ${stuck.detail}`}`,
  publish: {
    abandon: 'Go on without it',
    abandoned: 'Went on without it',
  },
  /** Its pull request held by the merge queue: trying again takes it out of the queue first, then pushes. */
  outOfQueue: { again: 'Take it out of the queue and push', tryingAgain: 'Taking it out of the queue' },
  reminded: { what: 'Reminded it to report', result: 'it stopped again' },
  /** Its service tried again after growing pauses (ADR-060): one line for all the tries. */
  waited: { what: 'Tried again 3 times', result: 'it failed each time' },
  /** An agent out of usage: told nothing, since it would hit the same limit; handed on, or tried again once it is back. */
  out: {
    again: (agent: string) => `Try ${agent} again`,
    tryingAgain: (agent: string) => `Trying ${agent} again`,
  },
  /** The lead stopped to wait for the person's answer. */
  waiting: { kicker: 'Waiting on you', tell: 'Answer the lead', tellPlaceholder: 'What should it do?', send: 'Send the answer' },
  review: {
    /** Its try again: the review again, on the reviewer it had. */
    again: 'Review again',
    tryingAgain: 'Reviewing again',
    retry: 'Review with another model',
    retryLabel: 'Review with',
    retried: (agent: string) => `Reviewing with ${agent}`,
    skip: 'Skip the review',
    skipped: 'Skipped the review',
    accept: 'Accept it as it is',
    accepted: 'Accepted as it is',
  },
}

/** What the rules keep for the person (PermissionCall.tsx). */
const permission = {
  /** Under a card the project always asks about, whatever else would answer. */
  held: (project: string) => `${project} always asks about this.`,
  allowEverything: 'Allow everything on this task',
  rules: 'Change it in Rules',
}

/** Moving a task where its lead's model isn't offered (MovePick.tsx). */
const movePick = { owner: 'Lead' }

export const asks = { stuck, limit, permission, movePick }
