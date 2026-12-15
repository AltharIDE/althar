import type { Hosting, Person } from '@althar/connectors'
import { Duration, Effect, Option, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { botLogin, botName, knownAgents, reviewerBot } from '../../connections/codeHosts/reviewerBots'
import { spanOf } from '../../sessions/stalls/stallWatch'

/*
 * Another agent at work on a pull request (DEV-206): since the failure of its
 * checks that Althar's lead hasn't started on, in a run of failures, a bot
 * pushed a commit to it, or someone asked a bot that fixes code on it by
 * mentioning it: a coding agent its host names (`Hosting.codingAgents`), or a
 * bot that pushed to the pull request before. A review or triage bot asked
 * comments, and holds nothing. The failure is that agent's first: the lead
 * doesn't start fixing it, for up to OTHERS_WAIT (`othersWait` where a test
 * says) from the first time it held back in the run, and the thread says so;
 * failing still then, the lead fixes it, and the thread says that too. Checks
 * that pass meanwhile end the wait with nothing to fix, a push by the person
 * starts the run again, and the person speaking to the lead ends the wait: they
 * can always have it take them. How a host writes a mention, and whether a
 * commit's author is a bot, its adapter says (`Hosting.mentions`,
 * `CodeHost.madeBy`).
 */

/** How long Althar's lead holds back from failed checks, in a run of failures, while another agent is at work on its pull request. */
export const OTHERS_WAIT = Duration.minutes(20)

/** An agent at work, as the thread names it: its account, and what it is called. */
export interface Agent {
  readonly login: string
  readonly name: string
}

/** An agent as listening keeps it: who was asked, waited for, spoke, or made a commit (`sha`), a bot or not. */
const Kept = Schema.Struct({
  id: Schema.optional(Schema.String),
  login: Schema.String,
  name: Schema.String,
  sha: Schema.optional(Schema.String),
  bot: Schema.optional(Schema.Boolean),
})
const decodeKept = Schema.decodeUnknownOption(Schema.fromJsonString(Kept))

/** What an agent is called: as Althar knows it, as its host names it, or from its account. */
export const agentOf = (person: Pick<Person, 'login' | 'name'>): Agent => ({
  login: person.login,
  name: reviewerBot(person.login)?.name ?? (person.name?.replace(/\[bot\]$/i, '').trim() || botName(person.login)),
})

/** Whether two accounts are the same, as a host gives them in any case: `Copilot` is `copilot`. */
const same = (one: string, other: string) => botLogin(one) === botLogin(other)

/**
 * The agent words ask, mentioning it as their host reads a mention: a coding agent its host names, one Althar knows, or one
 * of `bots`, those that spoke on the pull request or pushed to it. Null where they ask none.
 */
export const askedIn = (hosting: Hosting, body: string, bots: ReadonlyArray<Person>): Agent | null => {
  const known = [...hosting.codingAgents, ...knownAgents].find((login) => hosting.mentions(body, login))
  if (known !== undefined) return agentOf({ login: known, name: null })
  const bot = bots.find((one) => one.bot && hosting.mentions(body, one.login))
  return bot === undefined ? null : agentOf(bot)
}

/**
 * Whether an agent asked fixes code: a coding agent its host names, or one of `pushers`, the bots that pushed to the pull
 * request. Asked, a review or triage bot only comments.
 */
export const fixesCode = (hosting: Hosting, agent: Agent, pushers: ReadonlyArray<string>) =>
  hosting.codingAgents.some((login) => same(login, agent.login)) || pushers.some((login) => same(login, agent.login))

/** What listening kept as `kind` on a pull request since `since`, in the order it heard it. */
const kept = (linkId: string, kind: 'bot_asked' | 'checks_waiting' | 'bot_heard' | 'made_by', since = '') =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ payload: string }>`
        SELECT payload FROM observations WHERE subject_type = 'external_link' AND subject_id = ${linkId} AND kind = ${kind}
          AND observed_at >= ${since} ORDER BY observed_at, rowid`
    return rows.flatMap((row) => Option.toArray(decodeKept(row.payload)))
  })

/** The agents someone asked on a pull request since `since`, latest first, as listening kept each ask. */
export const asksSince = (linkId: string, since: string) =>
  Effect.map(kept(linkId, 'bot_asked', since), (all) => all.toReversed().map(({ login, name }) => ({ login, name })))

/** What was kept as asking a bot on a pull request, by the words that asked: `asked:comment:12`. */
export const asksKept = (linkId: string) =>
  Effect.map(kept(linkId, 'bot_asked'), (all) => new Set(all.flatMap((one) => (one.id === undefined ? [] : [one.id]))))

/** The agent the lead first held back for on a pull request, from `since`, the wait's start. */
export const waitedFor = (linkId: string, since: string) =>
  Effect.map(kept(linkId, 'checks_waiting', since), (all) => (all[0] === undefined ? null : { login: all[0].login, name: all[0].name }))

/** The bots that spoke on a pull request, in any look: who a mention there may ask, with those that pushed to it. */
export const spokenBots = (linkId: string) =>
  Effect.map(kept(linkId, 'bot_heard'), (all) => all.map((one): Person => ({ id: one.login, login: one.login, name: one.name, bot: true })))

/** Who made each commit of a pull request listening asked its host about, by the commit (`CodeHost.madeBy`). */
export const makersOf = (linkId: string) =>
  Effect.map(
    kept(linkId, 'made_by'),
    (all) => new Map(all.flatMap((one) => (one.sha === undefined ? [] : [[one.sha, { ...one, bot: one.bot === true }] as const]))),
  )

const decodeSha = Schema.decodeUnknownOption(Schema.fromJsonString(Schema.Struct({ sha: Schema.optional(Schema.NullOr(Schema.String)) })))

/** The heads of a pull request Althar didn't push, as listening saw their checks: someone else's, the person's or a bot's. */
export const headsOf = (linkId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ kind: string; payload: string }>`
        SELECT kind, payload FROM observations WHERE subject_type = 'external_link' AND subject_id = ${linkId}
          AND kind IN ('checks', 'checks_running', 'pushed') ORDER BY observed_at, rowid`
    const shas = rows.map((row) => ({ kind: row.kind, sha: Option.getOrUndefined(decodeSha(row.payload))?.sha ?? null }))
    const ours = new Set(shas.flatMap((one) => (one.kind === 'pushed' && one.sha !== null ? [one.sha] : [])))
    return [...new Set(shas.flatMap((one) => (one.kind !== 'pushed' && one.sha !== null && !ours.has(one.sha) ? [one.sha] : [])))]
  })

/** Said as Althar's lead holds back from failed checks, for another agent at work on the pull request. */
export const waitingLine = (who: string, name: string, wait: number) =>
  `${who} is at work on ${name}, so the lead waits up to ${spanOf(wait)} before fixing the checks.`

/** Said as the lead goes ahead, the checks failing still once it waited. */
export const wentAheadLine = (who: string, name: string, wait: number) =>
  `The checks on ${name} still fail after ${spanOf(wait)} waiting for ${who}, so the lead is fixing them now.`
