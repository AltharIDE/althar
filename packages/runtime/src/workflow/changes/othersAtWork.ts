import type { Hosting, Person } from '@althar/connectors'
import { Duration, Effect, Option, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { botName, knownAgents, reviewerBot } from '../../connections/codeHosts/reviewerBots'
import { spanOf } from '../../sessions/stalls/stallWatch'

/*
 * Another agent at work on a pull request (DEV-206): since its checks first
 * failed, in a run of failures, a bot pushed a commit to it, or someone asked
 * a bot on it by mentioning it. The failure is that agent's first: Althar's
 * lead doesn't start fixing it, for up to OTHERS_WAIT (`othersWait` where a
 * test says) from the first time it held back in the run, and the thread
 * says so; failing still then, the lead fixes it, and the thread says that
 * too. Checks that pass meanwhile end the wait with nothing to fix, and a
 * push by the person starts the run again. How a host writes a mention, and
 * whether a commit's author is a bot, its adapter says (`Hosting.mentions`,
 * `CodeHost.madeBy`).
 */

/** How long Althar's lead holds back from failed checks, in a run of failures, while another agent is at work on its pull request. */
export const OTHERS_WAIT = Duration.minutes(20)

/** An agent at work, as the thread names it: its account, and what it is called. */
export interface Agent {
  readonly login: string
  readonly name: string
}

const decodeAgent = Schema.decodeUnknownOption(Schema.fromJsonString(Schema.Struct({ login: Schema.String, name: Schema.String })))

/** What an agent is called: as Althar knows it, as its host names it, or from its account. */
export const agentOf = (person: Pick<Person, 'login' | 'name'>): Agent => ({
  login: person.login,
  name: reviewerBot(person.login)?.name ?? (person.name?.replace(/\[bot\]$/i, '').trim() || botName(person.login)),
})

/**
 * The agent words ask, mentioning it as their host reads a mention: one Althar knows, or one of `bots`, those that spoke on
 * the pull request. Null where they ask none.
 */
export const askedIn = (hosting: Hosting, body: string, bots: ReadonlyArray<Person>): Agent | null => {
  const known = knownAgents.find((login) => hosting.mentions(body, login))
  if (known !== undefined) return agentOf({ login: known, name: null })
  const bot = bots.find((one) => one.bot && hosting.mentions(body, one.login))
  return bot === undefined ? null : agentOf(bot)
}

/** The first agent, of those kept as `kind` on a pull request since `since`, latest first where `latest`: who was asked, or waited for. */
const agentKept = (linkId: string, kind: 'bot_asked' | 'checks_waiting', since: string, latest: boolean) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ payload: string }>`
        SELECT payload FROM observations WHERE subject_type = 'external_link' AND subject_id = ${linkId} AND kind = ${kind}
          AND observed_at >= ${since} ORDER BY observed_at, rowid`
    for (const row of latest ? rows.toReversed() : rows) {
      const agent = decodeAgent(row.payload)
      if (Option.isSome(agent)) return agent.value
    }
    return null
  })

/** The latest agent someone asked on a pull request since `since`, as listening kept each ask. */
export const askedSince = (linkId: string, since: string) => agentKept(linkId, 'bot_asked', since, true)

/** The agent the lead first held back for on a pull request, from `since`, the wait's start. */
export const waitedFor = (linkId: string, since: string) => agentKept(linkId, 'checks_waiting', since, false)

/** Said as Althar's lead holds back from failed checks, for another agent at work on the pull request. */
export const waitingLine = (who: string, name: string, wait: number) =>
  `${who} is at work on ${name}, so the lead waits up to ${spanOf(wait)} before fixing the checks.`

/** Said as the lead goes ahead, the checks failing still once it waited. */
export const wentAheadLine = (who: string, name: string, wait: number) =>
  `The checks on ${name} still fail after ${spanOf(wait)} waiting for ${who}, so the lead is fixing them now.`
