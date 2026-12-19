import { createHash } from 'node:crypto'

import type { Comment, Review } from '@althar/connectors'
import type { ProjectId } from '@althar/domain'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { trusts } from '../../connections/codeHosts/reviewerBots'
import { Policies, trustedBotsOf } from '../../policy/policies'

/*
 * The rounds a trusted review bot takes (code-hosts § Review and triage bots). A bot that reviews again on every push
 * could keep a lead fixing for ever, so what it says reaches the lead in rounds, from the budget a project's review
 * has, and a finding the lead already took isn't sent again. All of it is kept as observations of the pull request's
 * link, so it survives a restart:
 *
 * - `bot_round`: a round the lead took, with the head of the pull request it answers. A push is a round, however many bots
 *   spoke since and however many looks it took to hear them: what a bot says at a head a round was already taken for joins
 *   that round, so two bots that comment a look apart on one push spend one round between them.
 * - `bot_finding`: a finding sent (or left), by its key.
 * - `bot_held`: a finding held back because the rounds ran out, with what it said, waiting for the person.
 * - `bot_release`: the person's answer: `again` (one more round, the held findings sent) or `leave` (let go of them).
 */

/** What a bot said, as a hold keeps it to send later: what `botFindingLine` reads of a comment or a review. */
export interface KeptSaid {
  readonly kind: 'comment' | 'review'
  readonly body: string
  readonly path: string | null
  readonly line: number | null
  readonly threadId: string | null
  readonly verdict: string | null
  readonly at: string
}

export interface HeldFinding {
  readonly key: string
  readonly login: string
  readonly name: string
  readonly said: KeptSaid
}

const squeezed = (text: string) => text.trim().replace(/\s+/g, ' ').toLowerCase()

/**
 * Which finding a bot's comment or review is: its account, the file and the words quoted, never the comment's id, as bots
 * delete a comment and post it again. A review without a file is its verdict and its words.
 */
export const findingKey = (login: string, said: Comment | Review) =>
  createHash('sha256')
    .update(
      [login.trim().toLowerCase(), 'verdict' in said ? `review:${said.verdict}` : (said.path ?? ''), squeezed(said.body)].join('\u0000'),
    )
    .digest('hex')
    .slice(0, 32)

export const keep = (said: Comment | Review): KeptSaid =>
  'verdict' in said
    ? { kind: 'review', body: said.body, path: null, line: null, threadId: null, verdict: said.verdict, at: said.at }
    : { kind: 'comment', body: said.body, path: said.path, line: said.line, threadId: said.threadId, verdict: null, at: said.at }

/** A kept finding as `botFindingLine` reads it. */
export const kept = (said: KeptSaid): Comment | Review =>
  (said.kind === 'review'
    ? { verdict: said.verdict, body: said.body, at: said.at }
    : { body: said.body, path: said.path, line: said.line, threadId: said.threadId, at: said.at }) as unknown as Comment | Review

/** Where a link's bot rounds stand: how many were taken, how many more the person granted, and what waits on them. */
export const botRoundsOf = (linkId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ kind: string; payload: string }>`
        SELECT kind, payload FROM observations
        WHERE subject_type = 'external_link' AND subject_id = ${linkId} AND kind IN ('bot_round', 'bot_release', 'bot_held')
        ORDER BY observed_at, rowid`
    let taken = 0
    let grants = 0
    let lastHead: string | null = null
    let held: Array<HeldFinding> = []
    for (const row of rows) {
      const payload = JSON.parse(row.payload) as Record<string, unknown>
      if (row.kind === 'bot_round') {
        taken += 1
        lastHead = typeof payload['sha'] === 'string' ? payload['sha'] : null
      } else if (row.kind === 'bot_release') {
        if (payload['how'] === 'again') grants += 1
        held = []
      } else
        held.push({
          key: String(payload['key']),
          login: String(payload['login']),
          name: String(payload['name']),
          said: payload['said'] as KeptSaid,
        })
    }
    return { taken, grants, held, lastHead }
  })

/**
 * Where a link's bot rounds stand now: what waits held counts only for bots the project trusts as it stands, so a bot turned
 * off in Project Settings while its findings wait has them ignored, never sent as a trusted bot's, and the hold the person is
 * shown, with its id, is of those that remain.
 */
export const botStandingOf = (link: { readonly id: string; readonly projectId: ProjectId }) =>
  Effect.gen(function* () {
    const standing = yield* botRoundsOf(link.id)
    if (standing.held.length === 0) return standing
    const trusted = trustedBotsOf((yield* (yield* Policies).current(link.projectId)).rules)
    return { ...standing, held: standing.held.filter((one) => trusts(trusted, one.login)) }
  })

/** Whether a finding was sent or left already, or waits held: the lead doesn't take it again. A key is hex, so it can't carry a wildcard. */
export const findingKnown = (linkId: string, key: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ n: number }>`
        SELECT count(*) AS n FROM observations
        WHERE subject_type = 'external_link' AND subject_id = ${linkId} AND kind IN ('bot_finding', 'bot_held')
          AND (payload LIKE ${`%"id":"finding:${key}"%`} OR payload LIKE ${`%"id":"held:${key}"%`})`
    return (row?.n ?? 0) > 0
  })

/**
 * Which hold Needs you shows, by its pull request's link and the findings it holds: an answer carries it, and where what waits
 * has changed since (it was answered, or the bot found more), the answer is refused, not applied to what the person never saw.
 */
export const holdIdOf = (linkId: string, held: ReadonlyArray<HeldFinding>) =>
  `${linkId}:${createHash('sha256')
    .update(
      held
        .map((one) => one.key)
        .toSorted()
        .join('\u0000'),
    )
    .digest('hex')
    .slice(0, 16)}`

const listed = (names: ReadonlyArray<string>) =>
  names.length <= 1 ? (names[0] ?? '') : `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`

/** The one line Needs you says for findings held for want of rounds. */
export const heldLine = (names: ReadonlyArray<string>, rounds: number) =>
  `${listed(names)} ${names.length === 1 ? 'has' : 'have'} found more after ${rounds} ${rounds === 1 ? 'round' : 'rounds'}. Let the lead take another, or leave them.`

/** The bots with findings held, by name, once each, in the order they spoke. */
export const heldNames = (held: ReadonlyArray<HeldFinding>) => [...new Set(held.map((one) => one.name))]
