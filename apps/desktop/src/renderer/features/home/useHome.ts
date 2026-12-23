import { useQuery } from '@tanstack/react-query'
import { useEffect, useMemo } from 'react'

import type { BoardSnapshot, HomeSnapshot } from '@althar/contracts'

import { heldError, homeOf } from '../../data/boards'
import { messageOf } from '../../data/client'
import { homeSince, keys, reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { sameHome, useHeld, useView } from '../../data/synced'
import { readHeadsAhead } from '../board/useBoard'
import { type WorkActions, useWorkActions } from '../board/useWorkActions'

/*
 * The home's view model: every project, and across them what waits on the
 * person, what runs, and what the loop did since they last left the home.
 * Its cards and calls are the window's store's, every project's open cards
 * held while it shows (data/boards.ts); what the loop did the window reads,
 * and reads again as a change touches it (the window's feed). What the loop did
 * is read from one moment for as long as the home is open, so nothing the
 * person hasn't seen goes while they look; on leaving, the runtime is told,
 * and the home is read again from then, ready for the next visit. Its
 * screen stays while the person is elsewhere (`KeptScreens`), hidden and
 * doing nothing: hiding is leaving, and showing again is opening.
 */

export interface HomeModel extends WorkActions {
  readonly home: HomeSnapshot | null
  /** The home's tasks and calls as a board, for the dock, which acts on either. */
  readonly board: BoardSnapshot | null
}

export const useHome = (): HomeModel => {
  const { client, cache, synced } = useServices()
  const read = useQuery(reads(client).home())
  const readHome = read.data ?? null
  // Every project's open cards, held while the home shows: its cards and calls, the person's presses over them. Every
  // project as listed, and as the home's read names them, which may be read first.
  const listedIds = useQuery(reads(client).projects()).data?.projects.map((project) => project.id)
  const ids = [...new Set([...(listedIds ?? []), ...(readHome?.projects.map((project) => project.id) ?? [])])]
  const opens = ids.map((projectId) => ({ of: 'open' as const, projectId }))
  useHeld(synced, ...opens)
  const stored = useView(synced.screens.home(), sameHome)
  const cards = useMemo(() => homeOf(stored), [stored])
  // Why the first that failed did: the projects', else a project's cards'.
  const heldWhy = [{ of: 'projects' as const }, ...opens].map(synced.why).find((why) => why !== undefined)
  const home = useMemo(
    () => (readHome === null || cards === null ? null : { ...readHome, tasks: cards.tasks, calls: cards.calls }),
    [readHome, cards],
  )
  const actions = useWorkActions(home?.tasks ?? null)

  // What the loop did is read from where the read the home opened on started, as long as it is open. Shown again while
  // the home is read anew from when the person left, from where that read starts.
  const fetching = read.isFetching
  useEffect(() => {
    if (home !== null && !fetching) homeSince(client).since ??= home.since
  }, [client, home, fetching])

  // Leaving the home, or the window going, is when the person last looked.
  useEffect(() => {
    const left = () => void client.leftHome().catch(() => undefined)
    window.addEventListener('pagehide', left)
    return () => {
      window.removeEventListener('pagehide', left)
      homeSince(client).since = undefined
      // Kept hidden while the person is elsewhere (KeptScreens, React's Activity), the home hears nothing. Stale at once,
      // so that showing it again reads it anew, as it is: not once the runtime answers, which may be after they are back.
      void cache.invalidateQueries({ queryKey: keys.home, refetchType: 'none' })
      void client.leftHome().then(
        () => cache.invalidateQueries({ queryKey: keys.home, refetchType: 'all' }),
        () => undefined,
      )
    }
  }, [client, cache])

  const board = useMemo(
    () => (home === null ? null : { cursor: home.cursor, tasks: home.tasks, calls: home.calls, settledTotal: 0 }),
    [home],
  )
  useEffect(() => readHeadsAhead(client, cache, board), [client, cache, board])

  return {
    ...actions,
    error: actions.error ?? (read.error === null ? heldError(stored.held, 'project', heldWhy) : messageOf(read.error)),
    home,
    board,
  }
}
