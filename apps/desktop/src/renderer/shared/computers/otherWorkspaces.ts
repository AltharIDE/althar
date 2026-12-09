import { useEffect } from 'react'

import type { WorkspaceState, WorkspacesHost, WorkspacesOverview } from '../../../workspaces/workspaces'
import {
  workspaceProblem,
  workspacesUi,
  keyOf,
  useWorkspacesOverview,
  useWorkspaceState,
  useWorkspacesUi,
} from '../../features/workspaces/useWorkspaces'
import { device } from '../words/device'

/*
 * The window's workspaces as it goes between them in place (main/windows/
 * windowPlaces.ts): every workspace it can go to, with what waits on the person in
 * each and what runs there, as main counts them from the windows on them
 * (glances.ts), live while one is connected, the one it's on said apart; and
 * going to one, which shows in the window at once and lasts until the workspace's
 * own window has taken its place. The workspaces' chip and its menu
 * (features/homes) and Home's line of what waits elsewhere (features/home)
 * both read it.
 */

export interface AHome {
  /** What main opens it by: `local`, or its saved id. */
  readonly id: string
  /** What main files its window and projects under: `local`, or its identity. */
  readonly key: string
  readonly name: string
  readonly local: boolean
  /** Calls waiting on the person there, where a window on it reads them now; 0 where none does. */
  readonly yours: number
  /** Tasks under way there, the same. */
  readonly working: number
  /** A window on it reads it now, parked or shown. */
  readonly live: boolean
}

/** Every workspace but the window's own, this computer first, each with what it last said of its projects. */
export const othersOf = (here: WorkspaceState, overview: WorkspacesOverview | null): AHome[] => {
  const own = keyOf(here.current.kind === 'local' ? 'local' : here.current.workspace)
  const of = (key: string) => {
    const projects = overview?.projects[key]
    const live = projects?.live === true
    const sum = (pick: (one: { working: number; yours: number }) => number) =>
      live ? (projects?.list.reduce((total, one) => total + pick(one), 0) ?? 0) : 0
    return { live, yours: sum((one) => one.yours), working: sum((one) => one.working) }
  }
  const workspaces: AHome[] = [
    { id: 'local', key: 'local', name: device.This, local: true, ...of('local') },
    ...(overview?.workspaces ?? []).map((workspace) => ({
      id: workspace.id,
      key: workspace.workspaceId,
      name: workspace.name,
      local: false,
      ...of(workspace.workspaceId),
    })),
  ]
  return workspaces.filter((workspace) => workspace.key !== own)
}

/** Whether the window has another workspace to go to: a saved workspace, or this computer from a workspace's window. */
export const goesElsewhere = (here: WorkspaceState, overview: WorkspacesOverview | null) =>
  here.current.kind !== 'local' || (overview?.workspaces.length ?? 0) > 0

/**
 * The window's workspaces, and going to one: in this window's place, at once as far as the window can show it (the menu
 * closes, and the workspace's name and a spinner take the chip until its window takes the place), or `apart`, in a window
 * of its own. A workspace that can't be gone to says why, in the menu, opened again.
 */
export const useOtherWorkspaces = (workspaces: WorkspacesHost | undefined) => {
  const here = useWorkspaceState(workspaces)
  const overview = useWorkspacesOverview(workspaces)
  const { going } = useWorkspacesUi()
  // The window hidden, its place taken, or another window in front: nothing is under way here any more.
  useEffect(() => {
    if (going === null) return
    const settle = () => workspacesUi.set({ going: null })
    const hidden = () => {
      if (document.visibilityState === 'hidden') settle()
    }
    document.addEventListener('visibilitychange', hidden)
    window.addEventListener('blur', settle)
    // Where main brought another window forward without this one losing focus, as a quiet run does.
    const timer = setTimeout(settle, 20_000)
    return () => {
      document.removeEventListener('visibilitychange', hidden)
      window.removeEventListener('blur', settle)
      clearTimeout(timer)
    }
  }, [going])
  const go = (workspace: Pick<AHome, 'id' | 'name'>, apart = false) => {
    if (workspaces === undefined) return
    const opening = apart && workspaces.openApart !== undefined ? workspaces.openApart(workspace.id) : workspaces.open(workspace.id)
    workspacesUi.set({ menu: false, problem: null, going: apart ? null : workspace.name })
    void opening.catch((error: unknown) =>
      workspacesUi.set({ going: null, problem: workspaceProblem(error), menu: workspacesUi.get().chips > 0 }),
    )
  }
  return { here, overview, others: here === null ? [] : othersOf(here, overview), going, go }
}
