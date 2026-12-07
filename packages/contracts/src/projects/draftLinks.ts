/*
 * A link that opens Althar on a project with a task drafted in its composer,
 * waiting for the person to send it: `althar://new?project=…&text=…`. The
 * phone app's own address for its new task (`/new`, its project by id) is the
 * same, so one link opens either. `project` is the project's id, or one of its
 * repositories as its code host names it (owner/name, its address there); the
 * home finds which (`FindProjects`). A link comes from anywhere, so it only
 * ever drafts: nothing in it is sent, started or changed, and what it says is
 * read here as text from outside, with its length capped and the characters
 * that would hide what it says taken out.
 */

/** The address a draft link starts with: the phone's new task, and the desktop's project with the task drafted. */
export const DRAFT_LINK = 'althar://new'

/** The most a link's task may say, in characters: a long issue's description fits. */
export const DRAFT_LINK_TEXT = 8_000

/** The most its project may be named by, in characters: an id, or a repository's address. */
export const DRAFT_LINK_PROJECT = 300

/** The most a whole link may be, before it is read at all: its text escaped, with room to spare. */
const LINK = 64 * 1024

/** What a draft link asks, read: the project it names and the task to draft there, or why it can't be opened. */
export type DraftLink =
  | { readonly kind: 'draft'; readonly project: string; readonly text: string }
  | { readonly kind: 'refused'; readonly why: 'no-project' | 'too-long' }

/**
 * Control characters but a tab and a line's end, and the characters that
 * format text unseen (bidirectional overrides, zero-width spaces, Unicode's
 * tags), which would let a link show the person one thing and say another to
 * the agent that reads it. The joiners that writing needs stay: emoji's and
 * Persian's.
 */
const HIDING = /(?![\t\n‌‍])[\p{Cc}\p{Cf}]/gu

/** A link's words as the composer takes them: its lines' ends as a line's end, nothing that hides what it says, no space round it. */
const cleaned = (text: string) => text.replace(/\r\n?/g, '\n').replace(HIDING, '').trim()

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
  const project = (url.searchParams.get('project') ?? '').trim()
  const text = cleaned(url.searchParams.get('text') ?? '')
  if (project === '') return { kind: 'refused', why: 'no-project' }
  if (project.length > DRAFT_LINK_PROJECT || text.length > DRAFT_LINK_TEXT) return { kind: 'refused', why: 'too-long' }
  return { kind: 'draft', project, text }
}

/** A draft link for a project and its task, as `draftLinkIn` reads it. */
export const draftLinkOf = (project: string, text: string): string =>
  `${DRAFT_LINK}?${new URLSearchParams({ project, text }).toString().replace(/\+/g, '%20')}`
