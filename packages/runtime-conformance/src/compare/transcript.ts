import { touchesAny } from '@althar/contracts'
import type { Role } from '@althar/provider-adapters/testing'

import type { Ran } from '../scenario/run'
import { alike, byName, causesTold, isApart, type Naming, objectByObject, placed } from './normalize'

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
  readonly projectId?: string | null
  readonly command?: string | undefined
  readonly objects?: ReadonlyArray<{ readonly kind: string; readonly of?: string; readonly id: string }>
}

/**
 * What the feed held of one step: each log's changes, object by object (`objectByObject`), the cards that moved apart
 * (`isApart`), and the objects they came with, each as it was last sent. How many changes a batch held, and so which of
 * them an object came with, is a matter of time. A change that comes with none has its client read again what it moved,
 * so a project sent before one that moves it is left out: how much of that change it says already is a matter of time too.
 * So is whether a card that changed and changed back was said in between: one sent as it was `shown` at a step before is
 * left out. A card is never said for when it moves next alone (`turnsAt`), so that is compared only where nobody was at
 * work: `during` it, a card said just before it was set and one said just after are the same.
 */
const feedOf = (
  events: ReadonlyArray<Heard>,
  { named, ordered }: Naming,
  told: ReturnType<typeof causesTold>,
  shown: Map<string, string>,
  during: boolean,
) => {
  const changed = ({ log, aggregateType, aggregateId, command }: Heard) => ({ log, kind: aggregateType, id: aggregateId, command })
  const others = events.filter((event) => event.aggregateType !== 'card')
  const compared = told(others.map(changed))
  const alone = others.map(({ objects: _objects, ...change }) => ({
    ...change,
    ...(compared(changed(change)) ? {} : { command: undefined }),
    sequence: null,
    checkpoint: null,
  }))
  const logs: Record<string, Array<unknown>> = {}
  for (const change of objectByObject(alone, changed, (one) => placed(alike(one, ordered, isApart))))
    (logs[named(change.log ?? '')] ??= []).push(alike(change, named, isApart))
  const cards = new Set(events.filter((event) => event.aggregateType === 'card').map((event) => named(event.aggregateId ?? '')))
  const last = new Map<string, NonNullable<Heard['objects']>[number]>()
  for (const { objects, aggregateType = '', aggregateId = '', projectId = null } of events) {
    const change = { aggregateType, aggregateId, projectId, threadId: null }
    if (objects === undefined && touchesAny(change, 'projects')) last.delete(`project ${projectId ?? ''}`)
    for (const object of objects ?? []) last.set(`${object.of ?? object.kind} ${object.id}`, object)
  }
  const objects = [...last]
    .map(([key, object]) => ({ key, object, by: `${ordered(key)} ${placed(alike(object, ordered, isApart))}` }))
    .toSorted((a, b) => (a.by < b.by ? -1 : a.by > b.by ? 1 : 0))
    .map(({ key, object }) => {
      const at = named(key)
      const timeless = at.startsWith('card ') && during ? { ...object, turnsAt: undefined } : object
      return [at, alike(timeless, named, isApart)] as const
    })
    .filter(([key, object]) => {
      if (!key.startsWith('card ')) return true
      const said = JSON.stringify({ ...(object as object), turnsAt: undefined })
      const back = shown.get(key) === said
      shown.set(key, said)
      if (back) cards.delete(key.slice('card '.length))
      return !back
    })
  return { logs, cards: [...cards].toSorted(), objects: Object.fromEntries(objects) as Record<string, unknown> }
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

/**
 * What a run told, its ids named in the order it is read: step by step, each answer and then its feed. Where the feed isn't
 * compared (`feedNames` false), as what it held of a step is a matter of time, it names only what nothing else told.
 */
export const transcriptOf = (ran: Ran, names: Naming, feedNames = true): Transcript => {
  const { named } = names
  const answers: Record<string, unknown> = {}
  const feed: Record<string, unknown> = {}
  const told = causesTold()
  const shown = new Map<string, string>()
  const hears = ({ step, feed: heard, during }: Ran['steps'][number]) => {
    feed[step] = feedOf(heard as ReadonlyArray<Heard>, names, told, shown, during === true)
  }
  for (const one of ran.steps) {
    answers[one.step] = alike(byName(one.given), named, isApart)
    if (feedNames) hears(one)
  }
  const { sessions, tools, prompts, given, answered } = ran.agents
  const agents = {
    sessions: byWhatTheySay(sessions, names),
    tools: alike(tools, named),
    prompts: byWhatTheySay(prompts, names),
    given: byRole(given, names),
    answered: byRole(answered, names),
  }
  if (!feedNames) ran.steps.forEach(hears)
  return { answers, feed, agents }
}
