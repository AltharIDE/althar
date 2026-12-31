import type { AgentStatus, HeldForConnection, HeldForExternal, Queued } from '@althar/contracts'
import { freesUpWords, heldBackWords } from '@althar/ui/chrome'
import { Brand } from '@althar/ui/foundations'
import { type PinnedDownload } from '@althar/ui/setup'
import { words } from '@althar/words'

import { device } from '../words/device'

/** A quiet wait names the condition and when it will next be checked, without an idle work clock. */
export const externalWaitWords = (wait: HeldForExternal, clock: (at: string) => string) =>
  words.app.conversation.agents.externalWait(
    wait.reason,
    wait.lastCheck === null ? null : clock(wait.lastCheck),
    clock(wait.nextCheck),
    wait.error,
  )

/*
 * How an agent is drawn: its mark, and its words. Who works is named by
 * model, from the agent's own list (see models.ts and modelNames.ts).
 */

/** Whether the person can pick the agent for work: it is installed here, and not signed out (one that doesn't say is let through). */
export const canPick = (agent: AgentStatus): boolean => agent.installed && agent.signIn !== 'signed_out'

const BRANDS: Readonly<Record<string, Brand>> = {
  'claude-code': Brand.Anthropic,
  codex: Brand.OpenAI,
  opencode: Brand.OpenCode,
  copilot: Brand.GitHubCopilot,
  'copilot-direct': Brand.GitHubCopilot,
  junie: Brand.Junie,
  grok: Brand.XAI,
  kimi: Brand.Moonshot,
  'mistral-vibe': Brand.Mistral,
  'qwen-code': Brand.Alibaba,
  antigravity: Brand.Antigravity,
}

export const brandOf = (agentId: string): Brand | undefined => BRANDS[agentId]

/** The work a step held for a usage limit stopped, as a card and the task's header say it: what waits. */
const heldWork = (step: string | null | undefined): 'alone' | 'review' | 'settle' | 'work' =>
  step === undefined ? 'alone' : step === 'review' || step === 'settle' ? step : 'work'

/**
 * What a step held for a usage limit waits for: the agent that ran out, and
 * when it is back; with the step, what waits too, where there is room for it,
 * as in the task's header. A card says Paused and shows its step already.
 * Held before it ran out (`left`, a new step steered clear of an agent nearly
 * out), it says it waits for the agent, which isn't out yet.
 */
export const waitsWords = (agent: string, at: string, step?: string | null, left?: number, resetUnknown = false) => {
  const said = words.app.conversation.agents
  return (left !== undefined && left > 0 ? said.waitsFor : resetUnknown ? said.outNoReset : said.outOfUsage)[heldWork(step)](agent, at)
}

/**
 * What a step held for the connection waits for (ADR-060): the connection,
 * while the computer is offline or its service out of reach; else the try
 * again at its service, which failed, and when. `at` says a time as the
 * window does.
 */
export const reconnectsWords = (held: HeldForConnection, at: (iso: string) => string) =>
  // Waiting on what stops its agent on this computer, as another task's card says it (DEV-285): never the provider's failure.
  held.local !== undefined
    ? words.app.conversation.agents.cantStart(held.local.replaceAll('`', ''))
    : held.offline || held.next === null
      ? words.app.conversation.agents.waitingForConnection
      : words.app.conversation.agents.tryingAgain(held.service, at(held.next))

/**
 * What work waiting for a free agent waits for (ADR-032): every agent this
 * computer runs at once is busy, as the load peek counts them. More busy than
 * that, by what the person started or after they lowered the number, says
 * how many are busy and how many run at a time. Held back while memory or the
 * CPU lets fewer work than the number, it says so and until when: a count of
 * busy agents under the number would read as room to spare.
 */
export const queuedWords = (queued: Queued, _where: string = device.this) =>
  queued.worker !== undefined
    ? workerWaitWords(queued.worker, queued)
    : queued.held === undefined
      ? words.app.conversation.agents.queued(queued.busy, queued.atOnce)
      : heldBackWords(queued.held)

/**
 * Work placed on one of the workspace's workers waits for that worker, and for nothing of this computer's: only while it is at
 * its own number, as many at work there as it runs at once (an older release runs one). Said with how busy it is against
 * that number: Waits for build-box · 3 of 3 at work.
 */
export const workerWaitWords = (worker: string, load?: Pick<Queued, 'busy' | 'atOnce'>) =>
  load === undefined
    ? words.app.conversation.agents.waitsForWorker(worker)
    : words.app.conversation.agents.waitsForBusyWorker(worker, load.busy, load.atOnce)

/** Why a task is held back, at length, for a hover: This Mac lets 1 agent work at a time, of your 4, until memory frees up. */
export const heldWhyWords = ({ atOnce, configured, held }: Queued, where: string = device.This): string | undefined =>
  held === undefined ? undefined : words.app.conversation.agents.heldWhy(where, atOnce, configured, freesUpWords(held))

/** How many may work for now, of the person's number, as Up next says it over what is held back: 1 of 4 at a time. */
export const atOnceWords = ({ atOnce, configured }: Queued) =>
  configured === undefined ? words.app.conversation.agents.atOnce(atOnce) : words.app.conversation.agents.atOnceOf(atOnce, configured)

/** Where a task waiting for a free agent stands in its project's line: Next in line, 2nd in line. */
export const inLineWords = (place: number) => words.app.conversation.agents.inLine(place)

/** Where a task waiting for a free agent stands in its project's line, as the chip over its composer says it: First in Up next, 2nd in Up next. */
export const upNextWords = (place: number) => words.app.conversation.agents.upNext(place)

/** How busy this computer's agents are, as work that waits for one says it: a count, never the tasks. */
export const busyWords = ({ busy, atOnce, worker }: Queued, _where: string = device.this) =>
  worker !== undefined ? workerWaitWords(worker, { busy, atOnce }) : words.app.conversation.agents.busy(busy, atOnce)

/**
 * Which tasks hold the agents, for a hover or a click on the wait line, a task kept only by what it left running with
 * what that is, as the chip over a composer says it (DEV-323): Fix checkout: bun run dev left running. None where Althar
 * doesn't know.
 */
export const holdersWords = ({ holders }: Queued): string | undefined => {
  const tasks = new Map<string, { title: string; count: number; left: ReadonlyArray<string> | undefined }>()
  for (const holder of holders ?? []) {
    const task = tasks.get(holder.taskId)
    const left = holder.kept ? holder.running.map((command) => command.name ?? command.label ?? command.command) : undefined
    if (task === undefined) tasks.set(holder.taskId, { title: holder.title, count: 1, left })
    else task.count += 1
  }
  const names = [...tasks.values()].map((task) =>
    task.left !== undefined
      ? words.app.conversation.agents.leftRunning(task.title, task.left)
      : task.count > 1
        ? words.app.conversation.agents.holding(task.title, task.count)
        : task.title,
  )
  return names.length ? names.join('\n') : undefined
}

/** How many of a project's tasks wait, where they wait for different things: 2 waiting. */
export const queuedCountWords = (n: number) => words.app.conversation.agents.queuedCount(n)

/**
 * The same, short, for a project's tasks on the home, which is this
 * computer's anyway: how many wait, and for what, in the line under the
 * project's name.
 */
export const queuedOfWords = (n: number, { busy, atOnce, held, worker }: Queued) => {
  const of = words.app.conversation.agents.queuedOf
  return worker !== undefined ? of.forWorker(n, worker) : held !== undefined ? of.heldBack(n, freesUpWords(held)) : of.busy(n, busy, atOnce)
}

/** What an agent signs in to in the browser, as the window names it: the plan, and the site that asks. */
const SIGN_IN: Readonly<Record<string, { readonly plan: string; readonly host: string }>> = {
  'claude-code': { plan: 'Claude', host: 'claude.ai' },
  codex: { plan: 'ChatGPT', host: 'chatgpt.com' },
  'copilot-direct': { plan: 'GitHub', host: 'github.com' },
  antigravity: { plan: 'Google', host: 'accounts.google.com' },
}

export const signInWordsOf = (agentId: string): { readonly plan: string; readonly host: string } =>
  SIGN_IN[agentId] ?? { plan: words.app.conversation.agents.signInAccount, host: words.app.conversation.agents.signInPage }

/** What an agent's maker puts on signing in from an app such as Althar, said before the person signs in (ADR-050). */
const CAUTIONS: Readonly<Record<string, string>> = {
  antigravity: words.app.conversation.agents.antigravityCaution,
}

export const signInCautionOf = (agentId: string): string | undefined => CAUTIONS[agentId]

/**
 * The agents whose sign-in in the browser comes back as a code to paste (Claude Code's page shows one), rather than to a
 * port on the computer the agent runs on: from a window on another computer's workspace, only theirs can finish in this one's
 * browser. The rest sign in there by a one-time code, where they have one, or in a terminal on the workspace.
 */
const PASTES_BACK: ReadonlySet<string> = new Set(['claude-code'])

/** The ways an agent signs in from this window: on another computer's workspace, a browser way only where it comes back as a code. */
export const waysFrom = (agent: Pick<AgentStatus, 'id' | 'ways'>, remote: boolean): AgentStatus['ways'] =>
  remote ? agent.ways.filter((way) => way !== 'browser' || PASTES_BACK.has(agent.id)) : agent.ways

/** Who makes an agent, as Settings says it under its name; none for one that runs anyone's models. */
const MAKERS: Readonly<Record<string, string>> = {
  'copilot-direct': 'Althar',
  'claude-code': 'Anthropic',
  codex: 'OpenAI',
  grok: 'xAI',
  kimi: 'Moonshot AI',
  'mistral-vibe': 'Mistral AI',
  antigravity: 'Google',
}

/** A download of one version from its maker (Antigravity's server, from Google), rather than a latest release on GitHub: who from, and which. */
export const pinnedOf = (agent: Pick<AgentStatus, 'id' | 'name' | 'download'>): PinnedDownload | undefined =>
  agent.download?.pinned == null ? undefined : { from: MAKERS[agent.id] ?? agent.name, version: agent.download.pinned }

/** What Settings says under an agent's name: who makes it, and its version, where known. */
export const agentLineOf = (agent: { readonly id: string; readonly version: string | null }): string | undefined => {
  const line = [MAKERS[agent.id], agent.version].filter((part) => part != null).join(' · ')
  return line === '' ? undefined : line
}
