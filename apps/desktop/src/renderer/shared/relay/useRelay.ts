import { ApiError, codeWords, type RelayReach } from '@althar/contracts'
import type { RelayMissedView, RelayStage } from '@althar/ui/setup'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useState } from 'react'

import { reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { useFeature } from '../window/features'

/*
 * Reach this computer from anywhere, as the window shows it (Settings › Your account, the head of Computers, Pair a
 * phone): how the home's relay stands, read again every few seconds while it connects and now and then otherwise, and
 * its switch and a new key, each shown at once and taken back with a line where the home refuses it. A home that runs
 * no relay of its own (a host's, or a build with no account) offers none: `view` is null.
 */

export const RELAY = ['relay', 'reach'] as const

/** How often it is read again: often while it connects, so On comes as it links. */
const CONNECTING_EVERY = 1_500
const RESTING_EVERY = 10_000

const problemOf = (error: unknown) =>
  error instanceof ApiError ? ((error.code === undefined ? undefined : codeWords(error.code)) ?? error.message) : String(error)

/** How the home's relay stands, as the kit's relay parts show it. */
export const stageOf = (reach: RelayReach): RelayStage => {
  switch (reach.state) {
    case 'on':
      return { kind: 'on' }
    case 'connecting':
      return reach.problem === undefined ? { kind: 'connecting' } : { kind: 'connecting', problem: reach.problem }
    case 'signed_out':
      return reach.why === 'removed' ? { kind: 'removed' } : reach.why === 'lapsed' ? { kind: 'lapsed' } : { kind: 'out' }
    case 'copied':
      return { kind: 'copied' }
    case 'stopped':
      return { kind: 'stopped', problem: reach.problem ?? 'Althar’s relay refused this computer.' }
    default:
      return { kind: 'off' }
  }
}

/** When a phone missed the home, as a person says it: "today at 8:12", or "on 5 Dec at 8:12". */
export const missedWhen = (at: number, now: Date = new Date()): string => {
  const then = new Date(at)
  const time = then.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' })
  if (then.toDateString() === now.toDateString()) return `today at ${time}`
  return `on ${then.toLocaleDateString(undefined, { day: 'numeric', month: 'short' })} at ${time}`
}

export interface RelayView {
  readonly stage: RelayStage
  readonly missed?: RelayMissedView
}

export function useRelay() {
  const { client } = useServices()
  const queries = useQueryClient()
  const [problem, setProblem] = useState<string | null>(null)
  // Behind the person's Althar account's feature flag, off until accounts ship: off, nothing of it is read or shown.
  const accountsOn = useFeature('accounts')
  const reach = useQuery({
    queryKey: RELAY,
    queryFn: () => client.getRelayReach(),
    enabled: accountsOn,
    staleTime: 0,
    retry: false,
    refetchInterval: (query) => (query.state.data?.state === 'connecting' ? CONNECTING_EVERY : RESTING_EVERY),
  })
  // Signing in turns it on, and signing out stops it: read again as either happens, not at the next round.
  const signedIn = useQuery({ ...reads(client).cloudAccount(), enabled: accountsOn }).data?.person != null
  useEffect(() => {
    void queries.invalidateQueries({ queryKey: RELAY })
  }, [signedIn, queries])
  // Shown as asked at once; the home's answer, or what it was before, once it comes.
  const optimistic = (next: (was: RelayReach) => RelayReach) => {
    setProblem(null)
    void queries.cancelQueries({ queryKey: RELAY })
    const was = queries.getQueryData<RelayReach>(RELAY)
    if (was !== undefined) queries.setQueryData<RelayReach>(RELAY, next(was))
    return { was }
  }
  const settle = {
    onError: (error: unknown, _given: unknown, context: { was: RelayReach | undefined } | undefined) => {
      queries.setQueryData(RELAY, context?.was)
      setProblem(problemOf(error))
    },
    onSuccess: (now: RelayReach) => queries.setQueryData(RELAY, now),
  }
  const switching = useMutation({
    mutationFn: (on: boolean) => client.setRelayReach({ on }),
    onMutate: (on: boolean) => optimistic((was) => ({ ...was, on, state: on ? 'connecting' : 'off', why: undefined, problem: undefined })),
    ...settle,
  })
  const renewing = useMutation({
    mutationFn: () => client.newRelayKey(),
    onMutate: () => optimistic((was) => ({ ...was, state: 'connecting', problem: undefined })),
    ...settle,
  })
  const data = reach.data
  const view: RelayView | null =
    !accountsOn || data === undefined || !data.switchable
      ? null
      : {
          stage: stageOf(data),
          ...(data.missed === undefined ? {} : { missed: { name: data.missed.name, when: missedWhen(data.missed.at) } }),
        }
  return {
    view,
    /** What the home refused, said once under what was pressed. */
    problem,
    set: (on: boolean) => switching.mutate(on),
    newKey: () => renewing.mutate(),
  }
}
