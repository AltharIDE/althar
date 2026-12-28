import type { Role } from '@althar/provider-adapters/testing'

import type { Ran } from '../scenario/run'
import { alike, causesTold, isApart, type Naming } from './normalize'

/*
 * What a run said, as another run of the same scenario says it too: each step's answer or refusal, what its feed held
 * between one settle and the next, log by log, and what its agents received.
 */

export interface Transcript {
  readonly answers: Readonly<Record<string, unknown>>
  readonly feed: Readonly<Record<string, unknown>>
  readonly agents: unknown
}

interface Heard {
  readonly _tag: string
  readonly log?: string
  readonly aggregateType?: string
  readonly aggregateId?: string
  readonly command?: string
  readonly objects?: ReadonlyArray<{ readonly kind: string; readonly of?: string; readonly id: string }>
}

/**
 * What the feed held of one step: each log's changes in its order, the cards that moved apart (`isApart`), and the
 * objects they came with, each as it was last sent. How many changes a batch held, and so which of them an object came
 * with, is a matter of time.
 */
const feedOf = (events: ReadonlyArray<unknown>, text: (text: string) => string) => {
  const logs: Record<string, Array<unknown>> = {}
  const cards = new Set<string>()
  const objects: Record<string, unknown> = {}
  const told = causesTold()
  for (const event of events as ReadonlyArray<Heard>) {
    const { objects: moved, ...change } = event
    if (event.aggregateType === 'card') cards.add(text(event.aggregateId ?? ''))
    else {
      const cause = told(event.log, event.aggregateType, event.command) ? {} : { command: undefined }
      const said = { ...change, ...cause, sequence: undefined, checkpoint: undefined }
      ;(logs[text(event.log ?? '')] ??= []).push(alike(said, text, isApart))
    }
    for (const object of moved ?? []) objects[text(`${object.of ?? object.kind} ${object.id}`)] = alike(object, text, isApart)
  }
  return { logs, cards: [...cards].toSorted(), objects }
}

/** What came from agents started at once, any of them first, in the order of what it says. */
const byWhatTheySay = (all: ReadonlyArray<unknown>, { named, ordered }: Naming) =>
  all
    .map((one) => ({ one, by: JSON.stringify(alike(one, ordered)) }))
    .toSorted((a, b) => (a.by < b.by ? -1 : a.by > b.by ? 1 : 0))
    .map(({ one }) => alike(one, named))

/** What each role's turns told, in the order they were played: two roles at work at once are in no order. */
const byRole = (all: ReadonlyArray<{ readonly role: Role }>, { named }: Naming) => {
  const roles: Partial<Record<Role, Array<unknown>>> = {}
  for (const { role, ...told } of all) (roles[role] ??= []).push(alike(told, named))
  return roles
}

export const transcriptOf = (ran: Ran, names: Naming): Transcript => {
  const { named } = names
  const answers: Record<string, unknown> = {}
  const feed: Record<string, unknown> = {}
  for (const { step, given, feed: heard } of ran.steps) {
    answers[step] = alike(given, named, isApart)
    feed[step] = feedOf(heard, named)
  }
  const { sessions, tools, prompts, given, answered } = ran.agents
  return {
    answers,
    feed,
    agents: {
      sessions: byWhatTheySay(sessions, names),
      tools: alike(tools, named),
      prompts: byWhatTheySay(prompts, names),
      given: byRole(given, names),
      answered: byRole(answered, names),
    },
  }
}
