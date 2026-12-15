import { type LinkHunt, taskLinkIn, taskLinkOf, type TaskLink } from '@althar/contracts'

/*
 * A link to a task carries no home: the window on this computer's home looks first, and where it hasn't the task, the
 * window of each other home is asked in turn (main/windows/windows.ts), one that shows before one parked. The homes
 * already asked travel with the link, so nothing is kept here between one window's answer and the next. A window asked
 * stays as it is, shown or parked: only the window that has the task is brought forward, as it says so
 * (`althar:link-found`). A home that couldn't answer counts as one without the task, and the hunt says so (`unreached`),
 * so where none has it the person is told Althar couldn't look everywhere.
 */

/** A window on a home, by the home's key (`local`, or the home's id), and whether it shows. */
export interface HomeWindow<W> {
  readonly window: W
  readonly home: string
  readonly shown: boolean
}

/** The window of the first home not asked yet, one that shows before one parked; none where every home was asked. */
export const nextHome = <W>(windows: ReadonlyArray<HomeWindow<W>>, asked: ReadonlyArray<string>): HomeWindow<W> | undefined => {
  const left = windows.filter((one) => !asked.includes(one.home))
  return left.find((one) => one.shown) ?? left[0]
}

/** What a hunt does to windows, said by main: which there are, and what each is told. */
export interface HuntWindows<W> {
  /** The windows that can answer, each with its home. */
  readonly windows: () => ReadonlyArray<HomeWindow<W>>
  /** This computer's window is brought forward and told no home has the task. */
  readonly nowhere: (link: Extract<TaskLink, { kind: 'task' }>, hunt: LinkHunt) => void
  /** The next home's window is told to look, and stays as it is. */
  readonly passOn: (window: W, link: Extract<TaskLink, { kind: 'task' }>, hunt: LinkHunt) => void
}

/**
 * A window on the home `from` hasn't the task a link names (or couldn't say): its link is read again as main reads one
 * from anywhere, and passed to the next home's window, or, where every home has been asked, told as nowhere. What isn't
 * the id of a task and a project, or isn't a list of homes, is ignored.
 */
export const passLinkOn = <W>(
  hunt: HuntWindows<W>,
  from: string,
  task: unknown,
  project: unknown,
  tried: unknown,
  unreached: unknown,
): void => {
  if (typeof task !== 'string' || (project !== null && typeof project !== 'string')) return
  const link = taskLinkIn(taskLinkOf(task, project))
  if (link === null || link.kind !== 'task') return
  const asked = [...(Array.isArray(tried) ? tried.filter((one): one is string => typeof one === 'string') : []), from]
  const next = nextHome(hunt.windows(), asked)
  const said = { tried: asked, unreached: unreached === true }
  if (next === undefined) hunt.nowhere(link, { ...said, nowhere: true })
  else hunt.passOn(next.window, link, { ...said, nowhere: false })
}
