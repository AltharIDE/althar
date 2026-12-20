import { createContext, useContext, useMemo } from 'react'
import { isLocalAddress, type Launch, THREAD_LINK_FEATURE, type ThreadItem } from '@althar/contracts'

import type { Client } from '../../data/client'
import { useServices } from '../../data/Services'
import { usePreferences } from '../../shared/window/usePreferences'
import type { RunContent } from '../../shared/thread/thread'
import type { PageRun } from '../../../main/browser/page'
import { pages } from './pages'

/*
 * Where a web address from a conversation opens (ADR-100): a run's address
 * always beside the conversation it belongs to; a link in the thread beside
 * it where it is a local address (what Althar and its agents run here) and
 * in the person's browser, where they're signed in, where it is the web,
 * unless Settings › Browser keeps every link beside or every link in their
 * browser. What isn't in a conversation opens in the person's browser.
 *
 * A link to one of the conversation's runs that has stopped, as a
 * prototype's page is once Althar restarted, brings it back in one press
 * (DEV-190): it opens beside the conversation and the run starts again where
 * it ran, with no agent, the page going on to it, where it was, once it
 * answers. The run is known by the port it answered at on this computer, as
 * the conversation's runs and their cards in its thread say: Althar's own
 * record of it, never a port probed.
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
  /** Runs one the page beside showed again, its card in the conversation: whether it went; null where it isn't this conversation's to run. */
  readonly again?: (run: PageRun) => Promise<boolean> | null
  /** Which of the conversation's runs an address on this computer is on, running or stopped; none for any other address. */
  readonly runAt?: (address: string) => PageRun | undefined
  /** Asks the conversation's agent, in the person's words, to start a page that doesn't answer again. */
  readonly ask?: (words: string) => void
}

/** What a conversation has of runs, for the page beside it: they say where it answers and run it again. */
export interface ConversationRuns {
  /** Those Althar runs of it now, as the runtime says them. */
  readonly launches: ReadonlyArray<Launch>
  readonly again: (run: PageRun) => Promise<boolean> | null
  /** The project they're of: where it has one, a stopped run's address brings the run back. */
  readonly projectId?: string
  /** Its thread's run cards, in the thread's order: where its runs answered, those gone since too. */
  readonly cards?: ReadonlyArray<RunContent>
  /** Sends its agent the person's words, as Ask the lead does where a page that doesn't answer can't be run again. */
  readonly ask?: (words: string) => void
}

/** What a run says of itself, for the page that opens it. */
export const runOpenedOf = (launch: Pick<Launch, 'id' | 'shown' | 'taskId' | 'runnableId'>): RunOpened => ({
  id: launch.id,
  shown: launch.shown ?? null,
  taskId: launch.taskId,
  runnableId: launch.runnableId,
})

/** A thread's run cards, in its order. */
export const runCardsOf = (items: ReadonlyArray<ThreadItem>): ReadonlyArray<RunContent> =>
  items.flatMap((item) => (item.kind === 'run' ? [item.content] : []))

/** The port an address answers at on this computer, where it is a local web address; null for any other. */
const portHere = (address: string): string | null => {
  if (!isLocalAddress(address)) return null
  const url = URL.parse(address)
  if (url === null) return null
  return url.port !== '' ? url.port : url.protocol === 'https:' ? '443' : '80'
}

/**
 * Which of a conversation's runs an address on this computer is on, by the port it answers or answered at: one running
 * there first, else the newest that answered there, as its runs and its thread's cards say. A run of a branch's copy
 * isn't one: running it again fetches its branch, which the page doesn't know.
 */
export const runAtOf = (address: string, runs: ConversationRuns): PageRun | undefined => {
  const port = portHere(address)
  const { projectId } = runs
  if (port === null || projectId === undefined) return undefined
  const at = (url: string | null) => url !== null && portHere(url) === port
  const own = runs.launches.filter((launch) => launch.branch == null && at(launch.url))
  const launch = own.find((one) => one.ended === null) ?? own.at(-1)
  if (launch !== undefined) return { projectId, ...runOpenedOf(launch) }
  const card = runs.cards?.findLast((one) => one.ref == null && at(one.url))
  if (card === undefined) return undefined
  return { projectId, id: card.launchId, shown: card.shown ?? null, taskId: card.taskId, runnableId: card.runnableId ?? null }
}

/**
 * Where a page goes back to on a run started again: the new run's address, with the path, query and fragment it was
 * at, as a direction picked on a prototype is. A run on a worker answers at an address of Althar's own, which says
 * none of that: its own.
 */
export const spotOn = (was: string, next: string): string => {
  const before = URL.parse(was)
  const after = URL.parse(next)
  if (before === null || after === null || !isLocalAddress(was) || !isLocalAddress(next)) return next
  return `${after.origin}${before.pathname}${before.search}${before.hash}`
}

/** What a page knows of its run, as it opens it again. */
const openedOf = (run: PageRun): RunOpened => ({ id: run.id, shown: run.shown, taskId: run.taskId, runnableId: run.runnableId })

/**
 * Runs a run again from its page or a link to it, where it ran: through its conversation, its card there, where it is
 * the conversation's to run; else itself, with no card. The page shows it starting at once and goes on to it once it
 * answers (PageView); where it is refused, the page says it didn't start.
 */
export const startAgain = (
  owner: string,
  run: PageRun,
  at: string,
  before: ReadonlyArray<string>,
  again: PageOpener['again'],
  client: Pick<Client, 'runProject'>,
) => {
  pages.restart(owner, { run, at, before, failed: false })
  const asked =
    again?.(run) ??
    client
      .runProject({
        projectId: run.projectId,
        taskId: run.taskId,
        threadId: null,
        ...(run.runnableId === null ? {} : { runnableId: run.runnableId }),
      })
      .then(() => true)
  void asked.then(
    (went) => {
      if (!went) pages.notRestarted(owner, run.id)
    },
    () => pages.notRestarted(owner, run.id),
  )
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
export const useOpener = (owner: string | null, onShow?: () => void, runs?: ConversationRuns): PageOpener => {
  const { client, host } = useServices()
  const browser = host.pages
  const links = usePreferences().preferences.browserLinks
  return useMemo(() => {
    if (owner === null || browser === undefined) return OUTSIDE
    const beside = (address: string, known?: RunOpened) => {
      pages.place(owner, 'beside')
      onShow?.()
      void (known === undefined ? browser.open(owner, address) : browser.open(owner, address, known)).then((opened) => {
        if (opened !== null) pages.known(opened)
      })
    }
    const launches = runs?.launches
    const again = runs?.again
    const runAt = runs?.projectId === undefined ? undefined : (address: string) => runAtOf(address, runs)
    return {
      // A run on a worker too: its preview opens beside, through Althar's tunnel to it (main's pages), with what is known of it.
      run: (address, known) => {
        const launch = known === undefined ? launches?.find((one) => one.url === address) : undefined
        beside(address, known ?? (launch === undefined ? undefined : runOpenedOf(launch)))
      },
      link: (address) => {
        const known = runAt?.(address)
        const running = known !== undefined && launches?.some((one) => one.id === known.id && one.ended === null) === true
        // One of its runs that stopped comes back: beside the conversation, started again where it ran, as Run again on its page does.
        if (known !== undefined && !running && again !== undefined) {
          beside(address, openedOf(known))
          startAgain(
            owner,
            known,
            address,
            (launches ?? []).map((one) => one.id),
            again,
            client,
          )
          return
        }
        if (linkOpensBeside(links, address)) beside(address)
        else outsideThread(address)
      },
      links,
      ...(again === undefined ? {} : { again }),
      ...(runAt === undefined ? {} : { runAt }),
      ...(runs?.ask === undefined ? {} : { ask: runs.ask }),
    }
  }, [owner, browser, client, links, onShow, runs])
}
