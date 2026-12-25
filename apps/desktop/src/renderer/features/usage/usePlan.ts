import { useQuery } from '@tanstack/react-query'
import { useMemo } from 'react'

import type { PlanUsage } from '@althar/contracts'

import { useAgentsSwitchedOff } from '../../data/models'
import { reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { useNow } from '../../shared/words/time'
import { planOf } from './plan'

/** What the window has of plan usage: null before it is first read, or if that failed. The feed keeps it whole as it changes. */
export const usePlanUsage = (): PlanUsage | null => {
  const { client } = useServices()
  const usage = useQuery(reads(client).planUsage()).data ?? null
  // An agent turned off goes at once, ahead of the runtime's next view, and stays gone over one from before the switch.
  const off = useAgentsSwitchedOff()
  return useMemo(() => (usage === null || off.size === 0 ? usage : without(usage, off)), [usage, off])
}

/** Plan usage with nothing of these agents: no account of theirs, and no warning that one's sign-in ends. */
const without = (usage: PlanUsage, off: ReadonlySet<string>): PlanUsage => ({
  accounts: usage.accounts.filter((account) => !off.has(account.agentId)),
  ...(usage.endings === undefined ? {} : { endings: usage.endings.filter((ending) => !off.has(ending.agentId)) }),
})

/** Every agent read, least room first, as the bar's gauge shows them. */
export const usePlan = () => {
  const usage = usePlanUsage()
  // The reset times say today's time or a day's, and the ages minutes: written again each minute.
  const now = useNow(true, 60_000)
  return useMemo(() => planOf(usage, new Date(now)), [usage, now])
}
