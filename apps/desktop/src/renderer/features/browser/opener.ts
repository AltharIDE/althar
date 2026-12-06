import { createContext, useContext, useMemo } from 'react'
import { isLocalAddress, type Launch, THREAD_LINK_FEATURE } from '@althar/contracts'

import { useServices } from '../../data/Services'
import { usePreferences } from '../../shared/window/usePreferences'
import type { PageRun } from '../../../main/browser/page'
import { pages } from './pages'

/*
 * Where a web address from a conversation opens (ADR-100): a run's address
 * always beside the conversation it belongs to; a link in the thread beside
 * it where it is a local address (what Althar and its agents run here) and
 * in the person's browser, where they're signed in, where it is the web,
 * unless Settings › Browser keeps every link beside or every link in their
 * browser. What isn't in a conversation opens in the person's browser.
 */

/** What the window knows of a run as it opens it: main keeps it beside the page, which says where it answers and runs it again. */
export type RunOpened = Omit<PageRun, 'projectId'>

export interface PageOpener {
  /** A run's address: beside the conversation, whatever the person keeps for links; with what is known of it, where it is. */
  readonly run: (address: string, known?: RunOpened) => void
  /** A link from the thread: beside the conversation or in the person's browser, by its address and as they keep links. */
  readonly link: (address: string) => void
  /** Where a link from the thread opens. */
  readonly links: 'local' | 'beside' | 'outside'
  /** Runs one the page beside showed again, its card in the conversation; false where it isn't this conversation's to run. */
  readonly again?: (run: PageRun) => boolean
}

/** What a run says of itself, for the page that opens it. */
export const runOpenedOf = (launch: Pick<Launch, 'id' | 'shown' | 'taskId' | 'runnableId'>): RunOpened => ({
  id: launch.id,
  shown: launch.shown ?? null,
  taskId: launch.taskId,
  runnableId: launch.runnableId,
})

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
export const useOpener = (
  owner: string | null,
  onShow?: () => void,
  runs?: { readonly launches: ReadonlyArray<Launch>; readonly again: (run: PageRun) => boolean },
): PageOpener => {
  const browser = useServices().host.pages
  const links = usePreferences().preferences.browserLinks
  const launches = runs?.launches
  const again = runs?.again
  return useMemo(() => {
    if (owner === null || browser === undefined) return OUTSIDE
    const beside = (address: string, known?: RunOpened) => {
      pages.place(owner, 'beside')
      onShow?.()
      void (known === undefined ? browser.open(owner, address) : browser.open(owner, address, known)).then((opened) => {
        if (opened !== null) pages.known(opened)
      })
    }
    return {
      // A run on a worker too: its preview opens beside, through Althar's tunnel to it (main's pages), with what is known of it.
      run: (address, known) => {
        const launch = known === undefined ? launches?.find((one) => one.url === address) : undefined
        beside(address, known ?? (launch === undefined ? undefined : runOpenedOf(launch)))
      },
      link: (address) => (linkOpensBeside(links, address) ? beside(address) : outsideThread(address)),
      links,
      ...(again === undefined ? {} : { again }),
    }
  }, [owner, browser, links, onShow, launches, again])
}
