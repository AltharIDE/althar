import { words } from '@althar/words'
import { createContext, type ReactNode, useCallback, useContext, useEffect, useEffectEvent, useState, useSyncExternalStore } from 'react'
import { useNavigate, useRouterState } from '@tanstack/react-router'

import { LoadMeter, Offline, ProjectTabs, TitleBar } from '@althar/ui/chrome'
import { commandDown, modKey, primaryDown, Room } from '@althar/ui/foundations'

import { useServices } from '../../data/Services'
import { HomeButton } from '../workspaces/WorkspaceConnections'
import { shownAddress } from '../../../main/browser/addresses'
import { pages, usePageTabs } from '../browser/pages'
import { SearchNotice } from '../finder/SearchNotice'
import { FinderView } from '../finder/FinderView'
import { useNews } from '../news/useNews'
import { QuickSettings } from '../settings/QuickSettings'
import { CarriedAtFoot, CarriedBack, CarriedPlace } from '../../shared/dictation/Carried'
import { LooseDictation, type Place, placeLoose } from '../../shared/dictation/Loose'
import { PlanBar } from '../usage/PlanBar'
import { SignInEnding } from '../usage/SignInEnding'
import { SignedOutLine } from '../../shared/account/SignedOutLine'
import { useFeature } from '../../shared/window/features'
import { useWindowChrome } from '../../shared/window/useWindowChrome'
import { useOnline } from '../../shared/window/useOnline'
import type { Destination } from '../../shared/dictation/sessions'
import { LinkCopied } from '../../shared/links/LinkCopied'
import { LinkDrafts } from './LinkDrafts'
import { tabsStoreOf } from './store'
import { beside, byNumber } from './tabs'
import s from './Tabs.module.css'
import { setLoadPeek, useLoadPeek } from '../../shared/window/loadPeek'
import { BarUpdates } from '../updates/BarUpdates'
import { SLOTS, useLoad } from './useLoad'
import { useTabs } from './useTabs'

const text = words.app.projects.tabsFrame

/*
 * Every screen under the window's tabs: the home's, Althar's settings' while
 * they are open, Althar's own (what's new, with a quiet dot after an update
 * until it's looked at, and what's coming next) until it's closed, then each
 * open project's. ⌘1 goes to the home, ⌘2 to ⌘8 to
 * the projects in order, ⌘9 to the last, and Control-Tab to the next tab
 * (with Shift, the one before), as in a browser. ⌘N starts a new project in
 * a tab of its own, as the + does. ⌘K finds a task: in the project whose tab
 * has the window, or, on the home, in every project. ⌘U opens the peek of
 * the plan gauge, after CPU and memory, and again closes it. The tabs are the
 * window's one bar, with nothing of a screen's own: a project's views and a
 * task's faces are in the bar under it, the screen's header.
 * Before it, on every screen, how hard the computer works, in two short
 * meters the person may turn off (`useLoad`), and before them every update
 * under one glyph (`BarUpdates`: Althar's, the window's home's, its
 * workers'); that the computer is offline, and where it is, each in one quiet line; after it, at the very end, Althar's settings'
 * gear, whose quick settings ⌘, opens and closes, and whose All settings,
 * or ⌘⇧,, opens the settings' tab. Before there is any project there are no
 * tabs: the first screen has the whole window. Where the window has another
 * home to go to, the home it's on leads the bar, before the tabs, and its menu
 * takes the window to another home in place (features/workspaces/WorkspaceConnections.tsx).
 */

/** The settings' tab among the projects' ids, stepping from tab to tab: no project's id is empty. */
const SETTINGS_STOP = ''

const VisitContext = createContext<(threadId: string, projectId: string) => void>(() => undefined)

/** A new project's tab, as the screens under the tabs reach it. */
export interface NewTab {
  /** Starts one, or goes to the one being made; folders dropped are added to it. */
  readonly start: (files?: ReadonlyArray<File>) => void
  /** It was made: its tab becomes the project's, open on its conversation. */
  readonly made: (projectId: string) => void
  /** It closes, and nothing is made. */
  readonly close: () => void
}

/** Outside the tabs, as a screen is in a test, there is no new project's tab to start. */
export const NewTabContext = createContext<NewTab>({ start: () => undefined, made: () => undefined, close: () => undefined })

/** The new project's tab: starting one, and its end, made or closed. */
export const useNewTab = (): NewTab => useContext(NewTabContext)

/** Whether the window's bar is drawn here, so a screen knows not to draw one of its own. */
const TabBarContext = createContext(false)

/** A task screen says which project its thread is in, once it has read it, so that project's tab has the window. */
export const useVisit = (threadId: string, projectId: string | undefined) => {
  const visit = useContext(VisitContext)
  useEffect(() => {
    if (projectId !== undefined) visit(threadId, projectId)
  }, [visit, threadId, projectId])
}

/**
 * The view a project was last on (null before it was on one), and the way
 * to keep the one it is on now: it opens on it again, from its tab or back
 * from one of its tasks.
 */
export const useLastRoom = (projectId: string): readonly [Room | null, (room: Room) => void] => {
  const store = tabsStoreOf(useServices().client)
  const { kept, pending } = useSyncExternalStore(store.subscribe, store.get)
  const keep = useCallback((room: Room) => store.view(projectId, room), [store, projectId])
  return [kept?.rooms?.[projectId] ?? pending[projectId] ?? null, keep]
}

/**
 * The window's one bar, while there are tabs: the projects, how the computer
 * and the plans stand, Althar's settings, and the window's own buttons where the system draws none. Its own
 * component, so the maximized-state subscription lives only while it is here.
 */
function TabsBar({
  tabs,
  usage,
  quick,
  onQuick,
}: {
  tabs: ReturnType<typeof useTabs>
  usage: { readonly open: boolean; readonly set: (open: boolean) => void }
  /** Whether the quick settings are open. */
  quick: boolean
  onQuick: (open: boolean) => void
}) {
  const { host, client } = useServices()
  const chrome = useWindowChrome()
  const online = useOnline()
  // A sign-in to the person's Althar account that ended is said only while accounts are on (their feature flag).
  const accountsOn = useFeature('accounts')
  const load = useLoad(tabs.tabs.length > 0 || tabs.others.length > 0)
  // Its popover opens from the meter, or from what else says how this computer's agents stand (Up next, held back). The bar
  // gone, it is closed: a bar that comes back opens without it.
  const peek = useLoadPeek()
  useEffect(() => () => setLoadPeek(false), [])
  const { select, current } = tabs
  // Pages in tabs of their own, after the projects': each named by its title, or where it is; closed, the page goes, and its tab takes the window back to where it came from.
  const navigate = useNavigate()
  const pathname = useRouterState({ select: (state) => state.location.pathname })
  // Althar's own tab, until it's closed; an update with news brings it back, with its dot. On another computer's home, the
  // app's news is this computer's window's to tell: its tab shows there only while the window is on it.
  const news = useNews()
  const onAlthar = pathname === '/althar'
  const altharTab = news.tab && (client.connection === undefined || onAlthar)
  const pageTabs = usePageTabs(host.pages).map(({ owner, state }) => ({
    id: owner,
    title: state === null ? text.page : state.title.trim() || shownAddress(state.address) || text.page,
    current: pathname === `/pages/${owner}`,
    onSelect: () => void navigate({ to: '/pages/$owner', params: { owner } }),
    onClose: () => {
      pages.forget(owner)
      void host.pages?.close(owner)
    },
  }))
  return (
    <ProjectTabs
      tabs={tabs.tabs}
      home={tabs.home}
      onCloseHome={tabs.tabs.length > 0 || tabs.settings.open ? tabs.closeHome : undefined}
      onOpenHome={() => select(null)}
      current={current}
      pages={pageTabs}
      yours={tabs.yours}
      others={tabs.others}
      {...(tabs.settings.open
        ? { settings: { current: tabs.settings.current, onSelect: () => tabs.openSettings(), onClose: tabs.closeSettings } }
        : {})}
      {...(altharTab
        ? {
            althar: {
              current: onAlthar,
              news: news.unseen,
              onSelect: () => void navigate({ to: '/althar' }),
              onClose: () => {
                news.close()
                // The tab after it has the window: the first project's, else the home's.
                if (onAlthar) select(tabs.tabs[0]?.id ?? null)
              },
            },
          }
        : {})}
      onSelect={select}
      onPreview={tabs.preview}
      onClose={tabs.close}
      onReorder={tabs.reorder}
      onOpen={tabs.open}
      onNewProject={tabs.newProject}
      // The home the window is on, before its tabs, where it has another to go to (features/workspaces/WorkspaceConnections.tsx).
      start={<HomeButton place="start" />}
      end={
        <>
          <HomeButton />
          {/* Every update under one glyph, left of CPU and MEM: Althar's, the window's home's, its workers'. */}
          <BarUpdates />
          {load.glance !== null && (
            <LoadMeter
              open={peek}
              onOpenChange={setLoadPeek}
              load={load.glance}
              agents={load.agents}
              workers={load.workers}
              onWorker={load.openWorker}
              slots={SLOTS}
              onOpen={load.open}
              onHide={load.hide}
              text={load.text}
            />
          )}
          <PlanBar open={usage.open} onOpenChange={usage.set} />
          {!online && <Offline />}
          <SignInEnding />
          {accountsOn && <SignedOutLine />}
          <QuickSettings open={quick} onOpenChange={onQuick} onSettings={tabs.openSettings} />
        </>
      }
      // macOS draws its traffic lights over the bar; elsewhere the bar draws the window's own buttons as the desktop has them, or
      // none where the window manager draws the frame or a tiling compositor has none (useWindowChrome).
      lights={chrome.lights}
      {...(chrome.controls === undefined ? {} : { controls: chrome.controls })}
      text={{ newProjectKbd: modKey('N') }}
      maximized={chrome.window?.maximized === true}
      onCloseWindow={() => host.window('close')}
      onMinimize={() => host.window('minimize')}
      onToggleMaximize={() => host.window('toggle-maximize')}
    />
  )
}

/**
 * The bar for a screen shown without the tabs: nothing where the window's bar
 * is already there, so a screen on a tabbed route never draws a second one.
 */
export function BareBar({ className }: { className?: string }) {
  const barIsHere = useContext(TabBarContext)
  if (barIsHere) return null
  return <BareTitleBar className={className} />
}

/** The overlay bar itself, subscribing only while it is drawn. */
function BareTitleBar({ className }: { className?: string }) {
  const chrome = useWindowChrome()
  return (
    <TitleBar {...chrome} className={className} end={<HomeButton />}>
      <HomeButton place="start" />
    </TitleBar>
  )
}

export function TabsFrame({ children }: { children: ReactNode }) {
  const tabs = useTabs()
  // A project Manage workspaces asked for, in this window or another's: its tab, and the window on it.
  const showProject = useEffectEvent((projectId: string) => tabs.open(projectId))
  // New project, asked by main: from Manage workspaces, or with a folder chosen on this PC that's in this window's distro.
  const showNew = useEffectEvent((folder?: string) => tabs.newProject(undefined, folder))
  const { host: frameHost, client } = useServices()
  useEffect(() => frameHost.workspaces?.onProject(showProject), [frameHost.workspaces])
  useEffect(() => frameHost.workspaces?.onNewProject(showNew), [frameHost.workspaces])
  // Finding a task, in the project with the window or on the home in every one; from a composer too.
  const [finding, setFinding] = useState(false)
  // Where dictation said from anywhere goes, chosen from its pill.
  const [placing, setPlacing] = useState(false)
  // The plan gauge's peek, from any screen with the bar.
  const [usage, setUsage] = useState(false)
  // The quick settings, from the gear at the bar's end, and ⌘, on every screen.
  const [quick, setQuick] = useState(false)
  const { select, current, newProject, none, openSettings } = tabs
  const { open: settingsOpen, current: onSettings } = tabs.settings
  const open = tabs.tabs.map((tab) => tab.id)
  const order = open.join(' ')
  const newTab: NewTab = { start: newProject, made: tabs.made, close: tabs.closeNew }
  // Back to the composer dictation was carried from: the coordinator's conversation, or the task.
  const navigate = useNavigate()
  const back = useCallback(
    (to: Destination['back']) =>
      to !== null &&
      void (to.kind === 'coordinator'
        ? navigate({ to: '/projects/$projectId', params: { projectId: to.projectId }, search: { room: Room.Talk } })
        : navigate({ to: '/threads/$threadId', params: { threadId: to.threadId } })),
    [navigate],
  )
  // Dictation said from anywhere goes into the coordinator's composer of a project, or a task's, which opens with it.
  const place = useCallback(
    (to: Place) => {
      placeLoose(to)
      setPlacing(false)
      void (to.kind === 'coordinator'
        ? navigate({ to: '/projects/$projectId', params: { projectId: to.projectId }, search: { room: Room.Talk } })
        : navigate({ to: '/threads/$threadId', params: { threadId: to.threadId } }))
    },
    [navigate],
  )
  const openPlacing = useCallback(() => setPlacing(true), [])
  useEffect(() => {
    const ids = order === '' ? [] : order.split(' ')
    const onKey = (event: KeyboardEvent) => {
      if (event.defaultPrevented) return
      const command = primaryDown(event)
      // ⌘, opens and closes the quick settings; ⌘⇧, goes to the settings' tab. Once there is a project, and its bar.
      if (command && !event.altKey && event.code === 'Comma' && !none) {
        event.preventDefault()
        if (event.shiftKey) {
          setQuick(false)
          openSettings()
        } else setQuick((now) => !now)
        return
      }
      // ⌘K, Control-K off a Mac: once there is a project, a task to find.
      if (command && !event.shiftKey && !event.altKey && event.key.toLowerCase() === 'k' && !none) {
        event.preventDefault()
        setFinding(true)
        return
      }
      // ⌘U, Control-U off a Mac: the plan gauge's peek, opened and closed again by the same key, once there is its bar.
      if (command && !event.shiftKey && !event.altKey && event.key.toLowerCase() === 'u' && !none) {
        event.preventDefault()
        setUsage((open) => !open)
        return
      }
      // Before there is a project, this computer's first screen has ⌘N for a folder of its own; another computer's home's
      // welcome goes into New project, as its ways in do.
      if (
        commandDown(event) &&
        !event.shiftKey &&
        !event.altKey &&
        event.key.toLowerCase() === 'n' &&
        (!none || client.connection !== undefined)
      ) {
        event.preventDefault()
        newProject()
        return
      }
      if (primaryDown(event) && !event.altKey && !event.shiftKey && /^[1-9]$/.test(event.key)) {
        const id = byNumber(ids, Number(event.key), tabs.home)
        if (id === undefined) return
        event.preventDefault()
        select(id)
        return
      }
      if (event.ctrlKey && !event.metaKey && !event.altKey && event.key === 'Tab') {
        event.preventDefault()
        // The settings' tab, while open, is a stop between the home's and the projects'.
        const next = beside(
          settingsOpen ? [SETTINGS_STOP, ...ids] : ids,
          onSettings ? SETTINGS_STOP : current,
          event.shiftKey ? -1 : 1,
          tabs.home,
        )
        if (next === SETTINGS_STOP) openSettings()
        else select(next)
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [order, current, select, newProject, openSettings, settingsOpen, onSettings, none, tabs.home, client])
  return (
    <CarriedBack.Provider value={back}>
      <CarriedPlace.Provider value={openPlacing}>
        <VisitContext.Provider value={tabs.visit}>
          <NewTabContext.Provider value={newTab}>
            <TabBarContext.Provider value={!tabs.none}>
              <div className={s.frame}>
                {!tabs.none && <TabsBar tabs={tabs} usage={{ open: usage, set: setUsage }} quick={quick} onQuick={setQuick} />}
                <div className={s.screen}>{children}</div>
              </div>
              {finding && <FinderView projectId={current} onClose={() => setFinding(false)} onUsage={() => setUsage(true)} />}
              {placing && <FinderView projectId={current} onClose={() => setPlacing(false)} place={place} />}
              <SearchNotice />
              {/* Dictation carried from its composer, at the window's foot where no composer shows. */}
              <CarriedAtFoot />
              {/* Dictation from anywhere: it listens here where no composer shows. */}
              <LooseDictation projectId={current} />
              {/* A link that drafts a task in a project, said here where it can't be followed as it is. */}
              <LinkDrafts onNewProject={newProject} />
              <LinkCopied />
            </TabBarContext.Provider>
          </NewTabContext.Provider>
        </VisitContext.Provider>
      </CarriedPlace.Provider>
    </CarriedBack.Provider>
  )
}
