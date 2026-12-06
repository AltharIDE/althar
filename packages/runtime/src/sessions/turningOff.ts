import { Effect } from 'effect'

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
