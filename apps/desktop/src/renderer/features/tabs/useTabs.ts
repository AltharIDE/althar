import { words } from '@althar/words'
import { useQuery } from '@tanstack/react-query'
import { useNavigate, useRouterState } from '@tanstack/react-router'
import { useCallback, useEffect, useMemo, useState, useSyncExternalStore } from 'react'

import type { ProjectTab } from '@althar/ui/chrome'

import { useMerging } from '../../data/merges'
import { reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { kitInk } from '../../shared/words/inks'
import { yoursByProject } from '../board/lanes'
import { draftActions, draftsOf, inkOf } from '../newProject/draft'
import { FIRST_SECTION, type Section } from '../settings/setting/sections'
import { originStoreOf } from '../task/origin'
import { useWelcoming } from '../start/welcome'
import { keptStoreOf } from './kept'
import { arrived, closed, moved, settingsClosed, settingsOn, tabsStoreOf } from './store'
import { afterClosing, firstOpen, type Place, tabOf, whereOf } from './tabs'
import { useWarmHome, useWarmTabs } from './warm'

/*
 * The window's tabs: one for each project the person keeps open, with where
 * in each they last were, so pressing a tab goes back there. Going into a
 * project, from anywhere, gives it a tab. Every project's tab says whether
 * a task is under way there, from the projects, and what waits on the person
 * there, as that project's board counts it, from the home: again whenever a
 * project, a task, a run, a session or a call changes. A project being made
 * has a tab of its own, at the end, as a browser's new tab; made, it becomes
 * the project's tab, which has the project's id already. Althar's settings
 * have a tab too, beside the home's,
 * from going into them until it is closed, which goes back to the section
 * it was on.
 */

export const text = words.app.projects.projectTabs

const EMPTY_PLACES: Readonly<Record<string, Place>> = {}

export interface TabsModel {
  readonly home: boolean
  readonly closeHome: () => void
  readonly tabs: ReadonlyArray<ProjectTab>
  /** The projects without a tab. */
  readonly others: ReadonlyArray<ProjectTab>
  /** The project whose tab has the window; null for the home, and for the settings. */
  readonly current: string | null
  /** What waits on the person across every project. */
  readonly yours: number
  /** There is no project at all yet, as read, or the welcome is still on show: the first screen has the whole window. */
  readonly none: boolean
  /** Althar's settings: whether they have a tab, and whether it has the window. */
  readonly settings: { readonly open: boolean; readonly current: boolean }
  readonly select: (id: string | null) => void
  /** A tab is pointed at, a project's or (null) the home's: what it shows is read ahead, where the window doesn't hold it as it is. */
  readonly preview: (id: string | null) => void
  readonly close: (id: string) => void
  readonly open: (id: string) => void
  /** A project's tab moves before another's, or to the end: the order is kept. */
  readonly reorder: (id: string, beforeId: string | null) => void
  /** Starts a new project in a tab of its own, or goes to the one being made; folders dropped are added to it. */
  /** New project, with folders dropped on the window, or a folder on the workspace by its path, as main hands a distro's window one. */
  readonly newProject: (files?: ReadonlyArray<File>, path?: string) => void
  /** The new project was made: its tab is the project's own, open on Home, as a project with no kept view is. */
  readonly made: (projectId: string) => void
  /** The new project's tab closes, and nothing is made. */
  readonly closeNew: () => void
  /** A task was read: its project's tab has the window while it does. */
  readonly visit: (threadId: string, projectId: string) => void
  /** Goes into the settings: at a section, or the one their tab was last on. */
  readonly openSettings: (section?: Section | null) => void
  /** The settings' tab closes; where it had the window, the tab after it has it. */
  readonly closeSettings: () => void
}

export const useTabs = (): TabsModel => {
  const services = useServices()
  const { client } = services
  const navigate = useNavigate()
  const pathname = useRouterState({ select: (state) => state.location.pathname })
  const store = tabsStoreOf(client)
  const origins = originStoreOf(client)
  const { kept, threads } = useSyncExternalStore(store.subscribe, store.get)
  const drafts = draftsOf(client)
  const draft = useSyncExternalStore(drafts.subscribe, drafts.get)
  // Unread, or not read this time, the tabs keep what they last showed.
  const projects = useQuery(reads(client).projects()).data?.projects ?? null
  // What waits on the person in each project, as its board counts it: the home has the same cards, with the phase each is in now,
  // so a dot never lights for work the board puts in Running (a change whose checks run), or for a task kept for later.
  const home = useQuery({ ...reads(client).home(), enabled: projects !== null && projects.length > 0 }).data ?? null
  const { merging } = useMerging(home?.tasks ?? null)
  const yours = useMemo(() => (home === null ? new Map<string, number>() : yoursByProject(home, merging)), [home, merging])
  const yoursInProject = (projectId: string) => yours.get(projectId) ?? 0

  const where = whereOf(pathname)
  const known =
    where.kind === 'home' || where.kind === 'new' || where.kind === 'settings' || where.kind === 'page' || where.kind === 'althar'
      ? null
      : where.kind === 'project'
        ? where.projectId
        : threads[where.threadId]
  // A task whose project isn't read yet keeps the tab that had the window.
  const [shown, setShown] = useState<string | null>(null)
  if (known !== undefined && known !== shown) setShown(known)
  const current = known === undefined ? shown : known

  // The first time, before anything was kept, or once none of it is a project any more: the projects where something goes on.
  // The one with the window stays, though a list read before it was made doesn't have it yet.
  useEffect(() => {
    if (projects === null) return
    const ids = new Set(projects.map((project) => project.id))
    if (current !== null) ids.add(current)
    store.seed(firstOpen(projects), ids)
  }, [store, projects, current])

  // Going into a project, or one of its tasks, gives it a tab and keeps where in it the window is.
  const seeded = kept !== null
  const projectId = known ?? undefined
  // A task's place is its thread; the project's own, the project, which opens on the view it was last on.
  const threadId = where.kind === 'thread' ? where.threadId : undefined
  useEffect(() => {
    if (projectId === undefined || !seeded) return
    store.change(arrived(projectId, threadId !== undefined ? { kind: 'thread', threadId } : { kind: 'project' }))
  }, [store, projectId, threadId, seeded])

  // Going into the settings gives them a tab, and keeps the section they are on.
  const section = where.kind === 'settings' ? where.section : undefined
  useEffect(() => {
    if (section !== undefined && seeded) store.change(settingsOn(section))
  }, [store, section, seeded])

  const onHome = where.kind === 'home'
  const go = useCallback(
    (id: string | null, places: Readonly<Record<string, Place>>): Promise<void> => {
      if (id === null) {
        // Back to the home as it was left, a chat open in it; from the home itself, the home bare: the way back from its chat.
        const chat = onHome ? undefined : keptStoreOf(client).homeChat()
        return navigate({ to: '/', ...(chat === undefined ? {} : { search: { chat } }) })
      }
      const at = places[id] ?? { kind: 'project' }
      switch (at.kind) {
        case 'project':
          return navigate({ to: '/projects/$projectId', params: { projectId: id } })
        case 'thread':
          // The tab's place, not an opening of the task: back still goes where it was opened from.
          origins.byTab(at.threadId)
          return navigate({ to: '/threads/$threadId', params: { threadId: at.threadId } })
      }
    },
    [navigate, origins, onHome, client],
  )

  const byId = useMemo(() => new Map((projects ?? []).map((project) => [project.id, project])), [projects])
  // A project removed since keeps no tab.
  const open = (kept?.open ?? []).filter((id) => projects === null || byId.has(id))
  const tabs = open.flatMap((id) => {
    const project = byId.get(id)
    return project === undefined ? [] : [tabOf(project, yoursInProject(project.id))]
  })
  const places = kept?.places ?? EMPTY_PLACES
  // Every open tab's place stays in the window's cache, read ahead, so going to one never waits on the runtime.
  const preview = useWarmTabs(open, places)
  // And the home's, once there are projects: going back to it never waits either.
  const welcoming = useWelcoming()
  const previewHome = useWarmHome(projects !== null && projects.length > 0)
  // The project being made, at the end; once made, its own tab has its id, and stands in its place.
  const making: ProjectTab | null =
    draft === null || draft.made || open.includes(draft.id)
      ? null
      : {
          id: draft.id,
          name: draft.name.trim() === '' ? text.newProject : draft.name.trim(),
          seed: draft.id,
          ink: kitInk(inkOf(draft, projects ?? [])),
          running: false,
          yours: 0,
          fixed: true,
        }
  const onNew = where.kind === 'new'
  const onSettings = where.kind === 'settings'

  /** Ends the draft once the window has left its tab, so its page stays until the next one shows. */
  const leaving = (id: string, going: Promise<void>) =>
    void going.finally(() => {
      if (drafts.get()?.id === id) drafts.end()
    })

  const closeNew = () => {
    if (draft === null) return
    if (!onNew) return drafts.end()
    leaving(draft.id, go(afterClosing([...open, draft.id], draft.id), places))
  }

  const homeVisible = kept?.home !== false || (where.kind === 'home' && open.length === 0)
  const first = open[0]
  // With Home dismissed, the window never rests at /: a launch starts there, and so do the callers that go home on their own
  // (ProjectScreen once its project is removed, TaskScreen, the browser route's redirect). Deliberately, all of them fall
  // through to the first kept tab. This runs as an effect, after the store has filtered the kept tabs by the projects that
  // still exist, which a route's beforeLoad can't know yet.
  useEffect(() => {
    if (where.kind === 'home' && kept?.home === false && first !== undefined) void go(first, places)
  }, [where.kind, kept, first, go, places])

  return {
    home: homeVisible,
    closeHome: () => {
      if (open.length === 0 && !onNew && kept?.settings === undefined) return
      store.change((was) => ({ ...was, home: false }))
      if (where.kind === 'home') {
        if (first !== undefined) void go(first, places)
        else if (kept?.settings !== undefined) void navigate({ to: '/settings/$section', params: { section: kept.settings } })
      }
    },
    tabs: making === null ? tabs : [...tabs, making],
    others: (projects ?? []).filter((project) => !open.includes(project.id)).map((project) => tabOf(project, yoursInProject(project.id))),
    current: onNew ? (draft?.id ?? null) : current,
    yours: (projects ?? []).reduce((sum, project) => sum + yoursInProject(project.id), 0),
    // This computer's first screen, before there's a project or while the welcome is still on show over the one made on its
    // way: the window is all page, with no tabs. Anywhere else it has its bar, settings and Althar's page included, so there's
    // always a way back. A home on another computer always has it: its welcome sits under Home, with the gear and the home.
    none: client.connection === undefined && where.kind === 'home' && ((projects !== null && projects.length === 0) || welcoming),
    settings: { open: onSettings || kept?.settings !== undefined, current: onSettings },
    select: (id) => {
      if (id === null && kept?.home === false) store.change((was) => ({ ...was, home: true }))
      if (id !== null && id === making?.id) return void navigate({ to: '/new' })
      void go(id, places)
    },
    preview: (id) => {
      if (id === null) return previewHome()
      if (id !== making?.id) preview(id)
    },
    close: (id) => {
      if (id === making?.id) return closeNew()
      store.change(closed(id))
      // The last project's tab gone, the window falls back to Home, which is shown again rather than still dismissed.
      if (open.length === 1 && open[0] === id && kept?.home === false) store.change((was) => ({ ...was, home: true }))
      if (id === current && !onNew && !onSettings) void go(afterClosing(open, id), places)
    },
    reorder: (id, beforeId) => store.change(moved(id, beforeId)),
    open: (id) => {
      store.change((was) => ({ ...was, open: was.open.includes(id) ? was.open : [...was.open, id] }))
      void go(id, places)
    },
    newProject: (files, path) => {
      drafts.start()
      void navigate({ to: '/new' })
      if (files !== undefined && files.length > 0) void draftActions(services).drop(files)
      if (path !== undefined) void draftActions(services).addPath(path)
    },
    made: (projectId) => {
      store.change(arrived(projectId, { kind: 'project' }))
      drafts.change(projectId, (now) => ({ ...now, made: true }))
      leaving(projectId, navigate({ to: '/projects/$projectId', params: { projectId } }))
    },
    closeNew,
    visit: store.visit,
    openSettings: (at) => {
      const next = at ?? section ?? kept?.settings ?? FIRST_SECTION
      void navigate({ to: '/settings/$section', params: { section: next } })
    },
    closeSettings: () => {
      store.change(settingsClosed)
      // The tab after the settings' has the window: the first project's, else the home's.
      if (onSettings) void go(open[0] ?? null, places)
    },
  }
}
