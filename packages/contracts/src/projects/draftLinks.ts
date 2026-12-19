/*
 * A link that opens Althar on a project with a task drafted in its composer,
 * waiting for the person to send it: `althar://new?project=…&text=…`. It is
 * the phone app's own address for its new task (`/new`), which today reads
 * only `project`, and only as an id: a link by id opens the phone's new task
 * on its project, and its words, or a project named by its repository, wait
 * for the phone to read the link here and ask `FindProjects` too. `project`
 * is the project's id, or one of its repositories as its code host names it
 * (owner/name, its address there); the workspace finds which (`FindProjects`). A
 * link comes from anywhere, so it only ever drafts: nothing in it is sent,
 * started or changed, and what it says is read here as text from outside,
 * with its length capped, the characters that would hide what it says taken
 * out, and a command refused.
 */

/** The address a draft link starts with: the phone's new task, and the desktop's project with the task drafted. */
export const DRAFT_LINK = 'althar://new'

/** The most a link's task may say, in characters: a long issue's description fits. */
export const DRAFT_LINK_TEXT = 8_000

/** The most its project may be named by, in characters: an id, or a repository's address. */
export const DRAFT_LINK_PROJECT = 300

/** The most a whole link may be, before it is read at all: its text and project escaped, each character at most twelve, with room to spare. */
const LINK = 128 * 1024

/** What a draft link asks, read: the project it names and the task to draft there, or why it can't be opened. */
export type DraftLink =
  | { readonly kind: 'draft'; readonly project: string; readonly text: string }
  | { readonly kind: 'refused'; readonly why: 'no-project' | 'too-long' | 'command' }

/**
 * Control characters but a tab and a line's end, and the characters that
 * format text unseen (bidirectional overrides, zero-width spaces, Unicode's
 * tags), which would let a link show the person one thing and say another to
 * the agent that reads it. The joiners that writing needs stay: emoji's and
 * Persian's.
 */
const HIDING = /(?![\t\n\u200C\u200D])[\p{Cc}\p{Cf}]/gu

/** A link's words as the composer takes them: its lines' ends as a line's end, nothing that hides what it says, no space round it. */
const cleaned = (text: string) => text.replace(/\r\n?/g, '\n').replace(HIDING, '').trim()

/** Its project as the window shows it and the workspace looks for it: one line, with nothing in it unseen. */
const named = (project: string) => project.replace(/[\p{Cc}\p{Cf}]/gu, '').trim()

/** How many characters words are, as Unicode counts them: an emoji once, not as the two halves JavaScript's length counts. */
const characters = (text: string) => text.match(/./gsu)?.length ?? 0

/**
 * Words a composer would take as one of its commands rather than send
 * (`/model haiku`, `/clear`, or a lone `/word` its commands are found by),
 * done on Enter. A path that only starts with a slash (`/api/users returns
 * 500`) is words.
 */
const COMMAND = /^\/(?:\S*$|[\w-]+\s)/

/**
 * What a draft link asks, or null for any other: another address of
 * Althar's (`althar://pair`, the phone's), or none at all. A link with no
 * text opens its project with nothing drafted.
 */
export const draftLinkIn = (given: string): DraftLink | null => {
  if (!/^althar:\/\/new([/?#]|$)/i.test(given.trim())) return null
  if (given.length > LINK) return { kind: 'refused', why: 'too-long' }
  let url: URL
  try {
    url = new URL(given.trim())
  } catch {
    return null
  }
  if (url.hostname.toLowerCase() !== 'new' || (url.pathname !== '' && url.pathname !== '/')) return null
  const project = named(url.searchParams.get('project') ?? '')
  const text = cleaned(url.searchParams.get('text') ?? '')
  if (project === '') return { kind: 'refused', why: 'no-project' }
  // Its project as the workspace's call caps it.
  if (project.length > DRAFT_LINK_PROJECT || characters(text) > DRAFT_LINK_TEXT) return { kind: 'refused', why: 'too-long' }
  if (COMMAND.test(text)) return { kind: 'refused', why: 'command' }
  return { kind: 'draft', project, text }
}

/** A draft link for a project and its task, as `draftLinkIn` reads it. */
export const draftLinkOf = (project: string, text: string): string =>
  `${DRAFT_LINK}?${new URLSearchParams({ project, text }).toString().replace(/\+/g, '%20')}`

/*
 * A link that opens Althar on a task that exists: `althar://task?id=task_…&project=proj_…`. It holds ids and nothing
 * else (no title, no path, none of the task's words), so it is useless to anyone without the person's Althar, and
 * main reads it as it reads a draft link: the one address, its two ids by their shape, anything else in it refused. It
 * only opens: the window finds the task on this computer or a home it is paired with, and nothing is sent, started,
 * moved or changed. `project` is for the way on where the task isn't found: its board.
 */

/** The address a task link starts with. */
export const TASK_LINK = 'althar://task'

/** The most a task link may be, in characters: two ids and the words round them, with room to spare. */
export const TASK_LINK_LENGTH = 256

/** What a task link asks, read: the task to open, and the project it was in, or why it can't be opened. */
export type TaskLink =
  | { readonly kind: 'task'; readonly task: string; readonly project: string | null }
  | { readonly kind: 'task-refused'; readonly why: 'unreadable' | 'too-long' }

/** Any link Althar's window follows: a task drafted in a project, or a task opened. */
export type AppLink = DraftLink | TaskLink

const TASK_ID = /^task_[0-9a-f]{32}$/
const PROJECT_ID = /^proj_[0-9a-f]{32}$/

/**
 * What a task link asks, or null for any other address. A link to a task that holds anything but its two ids, repeats
 * one, names one that isn't an id, or is longer than two ids need is refused, never read in part.
 */
export const taskLinkIn = (given: string): TaskLink | null => {
  const text = given.trim()
  if (!/^althar:\/\/task([/?#]|$)/i.test(text)) return null
  if (text.length > TASK_LINK_LENGTH) return { kind: 'task-refused', why: 'too-long' }
  let url: URL
  try {
    url = new URL(text)
  } catch {
    return null
  }
  if (url.hostname.toLowerCase() !== 'task' || (url.pathname !== '' && url.pathname !== '/')) return null
  const unreadable: TaskLink = { kind: 'task-refused', why: 'unreadable' }
  if (url.hash !== '') return unreadable
  const names = [...url.searchParams.keys()]
  if (names.some((name) => name !== 'id' && name !== 'project') || new Set(names).size !== names.length) return unreadable
  const task = url.searchParams.get('id') ?? ''
  const project = url.searchParams.get('project')
  if (!TASK_ID.test(task) || (project !== null && !PROJECT_ID.test(project))) return unreadable
  return { kind: 'task', task, project }
}

/** A task link for a task and its project, as `taskLinkIn` reads it; the project left out where the task has none to say. */
export const taskLinkOf = (task: string, project: string | null): string =>
  `${TASK_LINK}?${new URLSearchParams(project === null ? { id: task } : { id: task, project }).toString()}`

/** Where a task link has been looked for: the homes whose windows were asked, and whether none is left, so the task is nowhere. */
export interface LinkHunt {
  /** Which look for a task this is, as main numbered it: what an earlier link's windows say after a later one began is let go. */
  readonly hunt: number
  readonly tried: ReadonlyArray<string>
  readonly nowhere: boolean
  /** A home that couldn't say whether it has the task was asked: where none has it, the task may be there. */
  readonly unreached: boolean
  /** A home of an older release, which can't look a task up by its id, was asked: where none has it, the task may be there. */
  readonly unsearched: boolean
}

/** What any link to Althar asks, or null for an address of Althar's that isn't one the window follows (the phone's pairing link). */
export const appLinkIn = (given: string): AppLink | null => draftLinkIn(given) ?? taskLinkIn(given)
