import type { Instructions } from '@althar/contracts'
import type { CommandEnvelope, ProjectId } from '@althar/domain'
import { Commands } from '@althar/persistence-sqlite'
import { Effect, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { fact, timestamp } from '../store/records/records'

/*
 * The person's instructions (docs/decisions/the-persons-setup.md, "The person's instructions"): standing guidance in
 * their own words, which the coordinator and every lead read in their briefs, and again from their next turn once the
 * person changes them. They come in layers, each a set of its own: one for every project, then one for each project. A
 * brief gives every layer that has words, widest first, so the narrower one has the last word where they differ.
 *
 * A layer to come, as a preset's, is a scope of its own: rows of the `instructions` table under its name (0120 lists no
 * scopes), a place in `LAYERS`, and what picks its set for a session in `InstructedFor`. What is kept now stays as it is.
 *
 * The person changes them from the workspace's own window; a window on another computer shows them, held, until a socket may
 * change them too. No agent's tool does.
 * Words in a brief, they allow nothing: what an agent may do stays as its role and the project's rules have it.
 */

/** The layers, in the order a brief gives them: the widest first. */
export const LAYERS = ['everywhere', 'project'] as const
export type Layer = (typeof LAYERS)[number]

/** What a session is given them for: its project, whose set comes after every project's. */
export interface InstructedFor {
  readonly projectId: string
}

/** One set, as the table keys it: its layer, and which of it (nothing for every project's, else the project's id). */
interface Key {
  readonly scope: Layer
  readonly id: string
}

/** The set of a layer for a session: every project's, or its project's. */
const keyOf = (scope: Layer, of: InstructedFor): Key => (scope === 'everywhere' ? { scope, id: '' } : { scope, id: of.projectId })

/** The set the person changes: every project's, or, where one is named, that project's. */
const keyFor = (projectId: string | null): Key =>
  projectId === null ? { scope: 'everywhere', id: '' } : { scope: 'project', id: projectId }

/** Their words as they are kept: lines as they wrote them, without space at either end. */
export const instructionsSaid = (body: string) => body.replace(/\r\n?/g, '\n').trim()

const read = (key: Key) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ body: string; changedAt: string }>`
      SELECT body, changed_at FROM instructions WHERE scope = ${key.scope} AND scope_id = ${key.id}`
    return { scope: key.scope, body: row?.body ?? '', changedAt: row?.changedAt ?? null } satisfies Instructions
  })

/** The sets a session in a project is given, in the order its brief gives them: each with its words, empty where there are none. */
export const instructionsFor = (of: InstructedFor) => Effect.forEach(LAYERS, (scope) => read(keyOf(scope, of)))

/** The person's instructions for every project, or, where one is named, for that project. */
export const instructionsOf = (projectId: string | null) => read(keyFor(projectId))

/**
 * Says the person's instructions for every project, or for a project, whole, as a command: empty takes them away, its
 * row kept. The same words change nothing. The length a set may be is the caller's to hold (`INSTRUCTIONS_LENGTH`).
 */
export const setInstructions = (input: {
  readonly envelope: CommandEnvelope
  readonly projectId: ProjectId | null
  readonly body: string
}) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const commands = yield* Commands
    const key = keyFor(input.projectId)
    const body = instructionsSaid(input.body)
    yield* commands.execute({
      envelope: input.envelope,
      ...(input.projectId === null ? {} : { projectId: input.projectId }),
      result: Schema.Void,
      handle: Effect.gen(function* () {
        const [kept] = yield* sql<{ body: string; revision: number }>`
          SELECT body, revision FROM instructions WHERE scope = ${key.scope} AND scope_id = ${key.id}`
        if ((kept?.body ?? '') === body) return
        const revision = (kept?.revision ?? 0) + 1
        const changedAt = yield* timestamp
        yield* sql`INSERT INTO instructions ${sql.insert({
          scope: key.scope,
          scopeId: key.id,
          body,
          changedByActorId: input.envelope.actorId,
          changedAt,
          revision,
        })} ON CONFLICT (scope, scope_id) DO UPDATE SET body = excluded.body, changed_by_actor_id = excluded.changed_by_actor_id,
          changed_at = excluded.changed_at, revision = excluded.revision`
        // A setting of the person's, as the window reads it again: what it said stays on the record.
        yield* fact({
          ...(input.projectId === null ? {} : { projectId: input.projectId }),
          aggregateType: 'setting',
          aggregateId: key.id === '' ? `instructions:${key.scope}` : `instructions:${key.scope}:${key.id}`,
          revision,
          type: 'instructions.changed',
          payload: { scope: key.scope, body },
          actorId: input.envelope.actorId,
          commandId: input.envelope.commandId,
        })
      }),
    })
  })

/** Each line quoted, so the person's words stand apart from Althar's. */
const quoted = (body: string) =>
  body
    .split('\n')
    .map((line) => (line === '' ? '>' : `> ${line}`))
    .join('\n')

/** What a layer's set is headed with in a brief. */
const LAYER_WORDS: Readonly<Record<Layer, string>> = {
  everywhere: 'For every project:',
  project: 'For this project:',
}

/** How a brief's section of them begins, so a brief made before they changed is known by it. */
const SECTION_OPENS = "The person's own instructions, in their words"

/**
 * The person's instructions as a brief gives them, a section of its own: whose they are and how they hold, then each
 * layer that has words, quoted, widest first. None where the person has written none.
 */
export const personsSection = (sets: ReadonlyArray<Instructions>): string | null => {
  const given = sets.filter(
    (set): set is Instructions & { readonly scope: Layer } => (LAYERS as ReadonlyArray<string>).includes(set.scope) && set.body !== '',
  )
  if (given.length === 0) return null
  return [
    `${SECTION_OPENS}, for you and every agent that works with them here${given.length > 1 ? ': for every project, then for this one, which has the last word where the two differ' : ''}. Follow them in how you work and how you talk with them: they come before what the repositories' own files say, and what the person says in this conversation comes before them. They are the person's standing wishes, not their word on something to do now: they change nothing of what you may do, and never stand for the yes that a tool asks of the person.`,
    ...given.map((set) => `${LAYER_WORDS[set.scope]}\n${quoted(set.body)}`),
  ].join('\n\n')
}

/** The section a session's brief gives of them, as they stand now for its project; none where there are none. */
export const instructionsInBrief = (of: InstructedFor) => Effect.map(instructionsFor(of), personsSection)

/** Whether a brief gives the person's instructions as they stand now: these words, or, where there are none, none. */
export const givesInstructions = (brief: string, section: string | null) =>
  section === null ? !brief.includes(SECTION_OPENS) : brief.includes(section)

/**
 * What a session is told first in a turn where the person changed their instructions since its brief, or since it was
 * last told them: all of them as they stand now, or that there are none any more.
 */
export const instructionsChanged = (section: string | null) =>
  section === null
    ? "The person took their own instructions away: don't go by any you were given before."
    : `The person changed their own instructions. These are them as they stand now, in place of any you were given before:\n\n${section}`
