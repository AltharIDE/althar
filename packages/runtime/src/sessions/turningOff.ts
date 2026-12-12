import { Effect } from 'effect'

import { Accounts } from '../agents/accounts/accounts'
import { PlanUsage } from '../agents/accounts/planUsage'
import { Models } from '../agents/models/models'
import { Sessions } from './sessions'

/*
 * Turning an agent off as a whole, or on again, as Settings › Agents' switch and the coordinator's settings do. Off, every
 * live session on it hands its thread on from its next turn (`leaveAgent`), and the plan's view is told again: that wakes
 * what waits on its reset to go where its work goes now, and takes a warning to sign in to it from the window's bar.
 */
export const turnAgentOff = (agentId: string, off: boolean) =>
  Effect.gen(function* () {
    yield* (yield* Models).setAgentOff({ agentId, off })
    if (off) yield* (yield* Sessions).leaveAgent(agentId)
    yield* (yield* PlanUsage).retell
  })

/**
 * Pausing an account, or resuming it, as Settings › Agents' menu and the coordinator's settings do. Nothing is stopped here: a
 * conversation on it moves on after its turn. The plan's view is told again, which wakes what waits on the account's reset to
 * go on another.
 */
export const pauseAccount = (accountId: string, paused: boolean) =>
  Effect.gen(function* () {
    yield* (yield* Accounts).pause(accountId, paused)
    yield* (yield* PlanUsage).retell
  })
