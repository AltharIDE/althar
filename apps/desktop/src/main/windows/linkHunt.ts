import { taskLinkIn, taskLinkOf, type LinkHunt, type TaskLink } from '@althar/contracts'

/*
 * A link to a task carries no workspace. Main numbers each look for one (`begin`), the window on this computer's workspace looks
 * first, and where it hasn't the task (or couldn't say), each other workspace is asked in turn: one with a window that shows,
 * then one parked, then a saved workspace with no window, whose window is opened for the look and closed again unless it has
 * the task. The numbers keep an earlier link's answers from reaching a later one: a window's answer to a look that a newer
 * link replaced is let go, and its window isn't moved. A window asked stays as it is: only the one that has the task is
 * brought forward, as it says so (`found`). A workspace that doesn't answer in time (its connection failed, its release is
 * another, its window closed) counts as one that couldn't say, and the hunt goes on to the next, so where none has the task
 * the person is told Althar couldn't look everywhere.
 */

/** How long a window asked has to answer before the next workspace is asked: its connection may be made first. */
export const HUNT_WAIT = 20_000

/** A window on a workspace, by the workspace's key (`local`, or the workspace's id), and whether it shows. */
export interface WorkspaceWindow<W> {
  readonly window: W
  readonly workspace: string
  readonly shown: boolean
}

/** A saved workspace, by its key, with how its window is opened, for a workspace that has none. */
export interface SavedWorkspace<W> {
  readonly workspace: string
  readonly open: () => W
}

/** The next workspace to ask: its window, or how to open one. */
export type NextWorkspace<W> = { readonly workspace: string; readonly window: W } | { readonly workspace: string; readonly open: () => W }

/** The first workspace not asked yet: one whose window shows, then one parked, then a saved workspace with no window; none where every workspace was asked. */
export const nextWorkspace = <W>(
  windows: ReadonlyArray<WorkspaceWindow<W>>,
  saved: ReadonlyArray<SavedWorkspace<W>>,
  asked: ReadonlyArray<string>,
): NextWorkspace<W> | undefined => {
  const left = windows.filter((one) => !asked.includes(one.workspace))
  const there = left.find((one) => one.shown) ?? left[0]
  if (there !== undefined) return { workspace: there.workspace, window: there.window }
  return saved.find((one) => !asked.includes(one.workspace) && !windows.some((window) => window.workspace === one.workspace))
}

type TaskOf = Extract<TaskLink, { kind: 'task' }>

/** What a hunt does to windows, said by main. */
export interface Hunting<W> {
  /** The windows that can answer, each with its workspace. */
  readonly windows: () => ReadonlyArray<WorkspaceWindow<W>>
  /** The saved workspaces, those with a window too. */
  readonly saved: () => Promise<ReadonlyArray<SavedWorkspace<W>>>
  /** A window is told to look, and stays as it is; `fresh` where it was opened for this, and has not loaded yet. */
  readonly tell: (window: W, link: TaskOf, hunt: LinkHunt, fresh: boolean) => void
  /** This computer's window is brought forward and told no workspace has the task. */
  readonly nowhere: (link: TaskOf, hunt: LinkHunt) => void
  /** Hears the window close, once; says how to stop hearing. */
  readonly closing: (window: W, then: () => void) => () => void
  readonly close: (window: W) => void
  /** Runs a thing later, once; says how to cancel it. */
  readonly later: (ms: number, then: () => void) => () => void
}

interface Waiting<W> {
  readonly window: W
  /** Whether the hunt opened it, and closes it again unless it has the task. */
  readonly opened: boolean
  readonly stop: () => void
}

/** The looks for a task a link names, one at a time. */
export const linkHunts = <W>(hunting: Hunting<W>) => {
  let current = 0
  let waiting: Waiting<W> | undefined

  /** The window being waited on is let go, the one the hunt opened closed with it. */
  const leave = (close: boolean) => {
    const one = waiting
    waiting = undefined
    if (one === undefined) return
    one.stop()
    if (close && one.opened) hunting.close(one.window)
  }

  const ask = async (id: number, link: TaskOf, tried: ReadonlyArray<string>, unreached: boolean, unsearched: boolean): Promise<void> => {
    leave(true)
    const saved = await hunting.saved().catch((): ReadonlyArray<SavedWorkspace<W>> => [])
    if (current !== id) return
    const said = { hunt: id, tried, unreached, unsearched }
    const next = nextWorkspace(hunting.windows(), saved, tried)
    if (next === undefined) return hunting.nowhere(link, { ...said, nowhere: true })
    let window: W
    try {
      window = 'window' in next ? next.window : next.open()
    } catch {
      return ask(id, link, [...tried, next.workspace], true, unsearched)
    }
    // It couldn't say in time, or went: the next workspace is asked, and the hunt keeps that one couldn't.
    const lost = () => {
      if (current !== id || waiting?.window !== window) return
      leave(true)
      void ask(id, link, [...tried, next.workspace], true, unsearched)
    }
    const off = hunting.closing(window, () => {
      // It is gone already: nothing is left to close.
      if (waiting?.window === window) waiting = { ...waiting, opened: false }
      lost()
    })
    const cancel = hunting.later(HUNT_WAIT, lost)
    waiting = { window, opened: !('window' in next), stop: () => (off(), cancel()) }
    hunting.tell(window, link, { ...said, nowhere: false }, !('window' in next))
  }

  return {
    /** A link to a task begins a look, and this is its number, for the window on this computer's workspace, which looks first. */
    begin: (): LinkHunt => {
      current += 1
      leave(true)
      return { hunt: current, tried: [], nowhere: false, unreached: false, unsearched: false }
    },
    /**
     * A window on the workspace `workspace` hasn't the task a link names (or couldn't say): its link is read again as main reads one
     * from anywhere, and the next workspace is asked, or, where every workspace has been, this computer's window is told it is
     * nowhere. What isn't the number of the look being made, the id of a task and a project, or a list of workspaces, is
     * ignored, as is an answer from a window that isn't the one asked.
     */
    missed: (
      from: W,
      workspace: string,
      id: unknown,
      task: unknown,
      project: unknown,
      tried: unknown,
      unreached: unknown,
      unsearched: unknown,
    ): void => {
      if (id !== current || typeof task !== 'string' || (project !== null && typeof project !== 'string')) return
      if (waiting !== undefined && waiting.window !== from) return
      const link = taskLinkIn(taskLinkOf(task, project))
      if (link === null || link.kind !== 'task') return
      const asked = [...(Array.isArray(tried) ? tried.filter((one): one is string => typeof one === 'string') : []), workspace]
      void ask(current, link, asked, unreached === true, unsearched === true)
    },
    /** A window has the task: whether its look is still the one being made, and so whether the window is brought forward and opens it. */
    found: (from: W, id: unknown): boolean => {
      if (id !== current || (waiting !== undefined && waiting.window !== from)) return false
      leave(false)
      return true
    },
  }
}
