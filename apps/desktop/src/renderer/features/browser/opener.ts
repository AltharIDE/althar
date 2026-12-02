import { createContext, useContext, useEffect, useMemo, useRef } from 'react'
import { isLocalAddress, type Launch, THREAD_LINK_FEATURE } from '@althar/contracts'

import { useServices } from '../../data/Services'
import { usePreferences } from '../../shared/window/usePreferences'
import { pages } from './pages'

/*
 * Where a web address from a conversation opens (ADR-100): a run's address
 * always beside the conversation it belongs to; a link in the thread beside
 * it where it is a local address (what Althar and its agents run here) and
 * in the person's browser, where they're signed in, where it is the web,
 * unless Settings › Browser keeps every link beside or every link in their
 * browser. What isn't in a conversation opens in the person's browser.
 */

export interface PageOpener {
  /** A run's address: beside the conversation, whatever the person keeps for links. */
  readonly run: (address: string) => void
  /** A link from the thread: beside the conversation or in the person's browser, by its address and as they keep links. */
  readonly link: (address: string) => void
  /** Where a link from the thread opens. */
  readonly links: 'local' | 'beside' | 'outside'
  /**
   * A run on a worker the page beside shows, by its id, as the conversation knows it: where it answers there, and
   * whether it has stopped, which a run gone from the list has too. Null for one it never knew.
   */
  readonly runOf?: (launchId: string) => { readonly shown: string | null; readonly stopped: boolean } | null
  /** Runs one again where it ran, by its id. */
  readonly again?: (launchId: string) => void
}

/** The runs of the conversation, for the page beside it: what it lists, and how one runs again. */
export interface OpenerRuns {
  readonly launches: ReadonlyArray<Launch>
  readonly again: (launch: Launch) => void
}

/* The person's browser, through the main process, which opens only web pages there. */
const outside = (address: string) => void window.open(address, '_blank')
/** A link from a thread, marked so the main process may send plain http to the person's browser. */
const outsideThread = (address: string) => void window.open(address, '_blank', THREAD_LINK_FEATURE)

const OUTSIDE: PageOpener = { run: outside, link: outsideThread, links: 'outside' }

/** Whether a link opens beside the conversation, as the person keeps links. */
export const linkOpensBeside = (links: PageOpener['links'], address: string): boolean =>
  links === 'beside' || (links === 'local' && isLocalAddress(address))

const Opener = createContext<PageOpener>(OUTSIDE)

/** The conversation's opener, for the runs' cards, pills and lists inside it. */
export const PageOpenerProvider = Opener.Provider

/** Where an address from the conversation on screen opens. */
export const usePageOpener = (): PageOpener => useContext(Opener)

/**
 * Opens pages beside an owner's conversation: the task's or the project's.
 * `onShow` puts the conversation on screen, as a task's other faces or a
 * project's board step aside for it.
 */
export const useOpener = (owner: string | null, onShow?: () => void, runs?: OpenerRuns): PageOpener => {
  const browser = useServices().host.pages
  const links = usePreferences().preferences.browserLinks
  // Each run the conversation listed, kept once it goes from the list as it is stopped: the page still says what it was of.
  const seen = useRef(new Map<string, Launch>())
  const launches = runs?.launches
  const again = runs?.again
  useEffect(() => {
    for (const launch of launches ?? []) seen.current.set(launch.id, launch)
  }, [launches])
  // A run its page ran again: the page goes on to the new one once it says where it answers.
  const following = useRef<Launch | null>(null)
  useEffect(() => {
    const was = following.current
    if (was === null || owner === null || browser === undefined) return
    const next = launches?.find(
      (launch) =>
        launch.id !== was.id &&
        launch.ended === null &&
        launch.url !== null &&
        launch.taskId === was.taskId &&
        launch.runnableId === was.runnableId,
    )
    if (next?.url == null) return
    following.current = null
    void browser.open(owner, next.url).then((opened) => {
      if (opened !== null) pages.known(opened)
    })
  }, [launches, owner, browser])
  return useMemo(() => {
    if (owner === null || browser === undefined) return OUTSIDE
    const listed = new Map((launches ?? []).map((launch) => [launch.id, launch]))
    const beside = (address: string) => {
      pages.place(owner, 'beside')
      onShow?.()
      void browser.open(owner, address).then((opened) => {
        if (opened !== null) pages.known(opened)
      })
    }
    return {
      // A run on a worker too: its preview opens beside, through Althar's tunnel to it (main's pages).
      run: beside,
      link: (address) => (linkOpensBeside(links, address) ? beside(address) : outsideThread(address)),
      links,
      ...(launches === undefined || again === undefined
        ? {}
        : {
            runOf: (launchId: string) => {
              const launch = listed.get(launchId) ?? seen.current.get(launchId)
              if (launch === undefined) return null
              return { shown: launch.shown ?? null, stopped: !listed.has(launchId) || launch.ended !== null }
            },
            again: (launchId: string) => {
              const launch = listed.get(launchId) ?? seen.current.get(launchId)
              if (launch === undefined) return
              following.current = launch
              again(launch)
            },
          }),
    }
  }, [owner, browser, links, onShow, launches, again])
}
