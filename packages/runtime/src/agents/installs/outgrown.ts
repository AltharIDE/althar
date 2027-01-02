import type { AgentDefinition } from '@althar/provider-adapters'
import { type Duration, Effect, Exit } from 'effect'

import type { Installs } from './installs'

/*
 * An agent the person has here whose program an update of Althar left behind: its adapter drives the version pinned now,
 * so the copy before counts as none. A session's start brings the one pinned, but no picker offers the models of an agent
 * that isn't here, so nobody would start one. It is brought as Althar opens, as it once came inside Althar's own update.
 */

/** How long after one that failed, as with the computer offline, it is tried again; then it is left to its first use, or the person. */
const AGAIN: ReadonlyArray<Duration.Input> = ['1 minute', '10 minutes', '1 hour']

/** Brings each of `agents` outgrown, one after another, and says each brought through `came`. */
export const bringOutgrown = <E, R>(
  installs: Pick<Installs['Service'], 'outgrown' | 'install'>,
  agents: ReadonlyArray<AgentDefinition>,
  came: (agentId: string) => Effect.Effect<unknown, E, R>,
) =>
  Effect.gen(function* () {
    for (const wait of [undefined, ...AGAIN]) {
      const left = agents.filter((agent) => installs.outgrown(agent))
      if (left.length === 0) return
      if (wait !== undefined) yield* Effect.sleep(wait)
      for (const agent of left) {
        // Brought meanwhile, by a session's start or the person's press.
        if (!installs.outgrown(agent)) continue
        yield* Effect.logInfo('Downloading the version of an agent that Althar needs now').pipe(Effect.annotateLogs({ agent: agent.id }))
        const brought = yield* Effect.exit(Effect.andThen(installs.install(agent), came(agent.id)))
        if (Exit.isFailure(brought))
          yield* Effect.logWarning('An agent’s new version couldn’t be downloaded', brought.cause).pipe(
            Effect.annotateLogs({ agent: agent.id }),
          )
      }
    }
  })
