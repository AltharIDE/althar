/**
 * What a task's card in the coordinator's thread says of its open errands, in one plain line at most: built from what Althar
 * knows of each, its tool, its waits and the pull request it acts on, never the record's own text. The board's card has no such
 * line: its word carries where the task stands, and what stops a merge is said on the task's change card, beside Merge
 * (`notMergedWords`). A merge the person asked for reads "In the merge queue" or "Merges once checks pass"; a wait the card's
 * pull request chip and checks already say reads nothing, nor does a step only its tool's name could say. Free text that still
 * reaches a card is made plain: addresses become their short form (#773) or go, "owner/repo branch" goes, and it keeps to one
 * short line, cut between words.
 *
 * The lead's own prompt keeps the full record (`errandLines`): this is the
 * person's.
 */

import { type ChangeSummary, standingOf } from '@althar/contracts'

import { knownWait, plainReason, stepWords, waitsWords } from './errandNotes'

/** One open or paused errand's waiting step, as its records keep it. */
export interface ErrandRecord {
  readonly tool: string
  readonly target: string
  readonly paused: boolean
  /** Why it is paused, in Althar's or the person's words: an objection, a hold. */
  readonly reason?: string | null | undefined
  /**
   * Where a merge stands as the merge line last read it (MergeLine's `standsOf`): its next move (merge, auto, enqueue,
   * update, red, conflict, stuck, settle), behind others in line, ahead (waiting only on a merge in flight), or waiting:
   * queued, checks, automerge, merging, empty, wait. Absent until the line has read it.
   */
  readonly stands?: string | null | undefined
  /** Why a merge can't go on, in a sentence for the person, as the line noted it with where it stands. */
  readonly why?: string | null | undefined
  /** Whether what it waits for of its task (a settled review, passing checks) has come; absent where it waits for nothing such. */
  readonly due?: boolean | undefined
  /** A step before it in its errand isn't a merge on its way (a tag, an approval, a merge held or stuck), so neither is this one. */
  readonly blocked?: boolean | undefined
  /** The step in a few plain words, as the agent that kept it put it, and its tool's arguments, where they name a tag. */
  readonly says?: string | null | undefined
  readonly request?: Readonly<Record<string, unknown>> | undefined
  readonly waits: ReadonlyArray<{ readonly kind: string; readonly target: string; readonly says?: string | undefined }>
}

/** What the card already shows of a pull request: its chip names it, its foot says its checks. */
export interface CardChange {
  readonly url: string
  readonly short: string
  readonly state: 'open' | 'merged' | 'closed'
  readonly queued?: boolean | undefined
  readonly conflicts?: boolean | null | undefined
  readonly checks: { readonly outcome: 'none' | 'running' | 'passed' | 'failed' } | null
}

/** The longest an errand's line runs, so it stays on one line of a card. */
export const LINE_MOST = 48

const QUEUES = new Set(['merge_queue', 'merge_train', 'merge_line', 'merge_in_flight'])
const MERGE_TOOL = 'merge_pull_request'

/** A pull request's or issue's number from its address, in its host's words: GitLab's merge requests are !, the rest #. */
const shortOfUrl = (url: string): string | null => {
  const merge = /\/-\/merge_requests\/(\d+)/.exec(url)
  if (merge !== null) return `!${merge[1]}`
  const numbered = /\/(?:pull|pulls|pull-requests|issues|-\/issues)\/(\d+)/.exec(url)
  return numbered === null ? null : `#${numbered[1]}`
}

const URL = /\bhttps?:\/\/[^\s)>\]]+/g
/** "AltharIDE/althar main": a repository's owner and name with the branch after it, which says nothing the card doesn't. */
const REPO_BRANCH = /(?<![\w./-])([\w-]+(?:\.[\w-]+)*)\/([\w-]+(?:\.[\w-]+)*)\s+([\w./-]*[\w-])(?![\w./-])/g
/** A file's path rather than a repository's: its name has an extension. */
const FILE = /\.[a-z]{1,5}$/i
/** A commit's hash, long or short, which means nothing to the person on a card: hex with a digit in it. */
const SHA = /\b(?:at\s+)?([0-9a-f]{7,40})\b/g

/** Cut to `most` characters between words, with an ellipsis where anything went. */
export const oneLine = (text: string, most = LINE_MOST): string => {
  const flat = text.replace(/\s+/g, ' ').trim()
  if (flat.length <= most) return flat
  const cut = flat.slice(0, most)
  const space = cut.lastIndexOf(' ')
  const kept = (space > most / 3 ? cut.slice(0, space) : cut).replace(/[\s,;:.–—-]+$/, '')
  return `${kept}…`
}

/**
 * Free text made fit for a card: each address its short form (#773) or
 * gone, "owner/repo branch" and commit hashes gone, tool names in words,
 * on one line cut between words. Empty where nothing is left.
 */
export const plainText = (text: string, most = LINE_MOST): string => {
  const words = text
    .replace(URL, (url) => {
      const trimmed = url.replace(/[.,;:]+$/, '')
      const short = shortOfUrl(trimmed)
      return `${short ?? ''}${url.slice(trimmed.length)}`
    })
    .replace(REPO_BRANCH, (whole, _owner: string, name: string) => (FILE.test(name) ? whole : ''))
    .replace(SHA, (whole, hash: string) => (/\d/.test(hash) ? '' : whole))
    .replace(/\b([a-z]+)_([a-z_]+)\b/g, (whole) => whole.replaceAll('_', ' '))
    // What the cuts left: a colon or comma with nothing before it, doubled ones, empty brackets.
    .replace(/\(\s*\)/g, '')
    .replace(/\s+([,.;:])/g, '$1')
    .replace(/([,;:])(?:\s*[,;:])+/g, '$1')
    .replace(/^[\s,;:.–—-]+/, '')
    .replace(/[\s,;:–—-]+$/, '')
    .replace(/\s+/g, ' ')
    .trim()
  if (words === '' || /^[.…]+$/.test(words)) return ''
  return oneLine(`${words.charAt(0).toUpperCase()}${words.slice(1)}`, most)
}

/** Tools whose steps Althar says in words of its own (`stepWords`); any other is said only as its agent put it, never by its name. */
const SAID_TOOLS = new Set(['push_tag', 'approve_release_run', 'publish_release'])

const sameUrl = (a: string, b: string) => a.replace(/\/+$/, '').toLowerCase() === b.replace(/\/+$/, '').toLowerCase()

/**
 * Why a merge is held, in a few words: its first clause, the tool that held it and the record's "the person" said as "you",
 * its own pull request as "it". Empty where nothing plain is left.
 */
const holdWords = (reason: string, own: string | undefined): string => {
  const clause = (reason.split(/:\s/)[0] ?? '')
    .replace(/\s+with\s+[a-z]+(?:_[a-z]+)+/g, '')
    .replace(/\bthe person[’']s\b/g, 'your')
    .replace(/\bthe person\b/g, 'you')
  const plain = plainText(clause, Number.MAX_SAFE_INTEGER).replace(/\.$/, '')
  const it = own === undefined ? plain : plain.replaceAll(new RegExp(`(?<![\\w#!])${own.replace(/[#!]/, '[#!]')}\\b`, 'g'), 'it')
  return it === '' ? '' : `${it.charAt(0).toLowerCase()}${it.slice(1)}`
}

/** A merge the person asked for, from where the merge line last read it stands, else from its pull request as the card shows it. */
const mergeLine = (errand: ErrandRecord, change: CardChange | undefined, named: string, queueShown: boolean): string | null => {
  const way = errand.waits.find((wait) => QUEUES.has(wait.kind))?.kind
  const of = named === '' ? '' : ` ${named}`
  const queue = way === 'merge_train' ? 'merge train' : 'merge queue'
  const queued = () => (queueShown ? null : `In the ${queue}${of === '' ? '' : `:${of}`}`)
  if (errand.paused) {
    const why = errand.reason == null ? '' : holdWords(errand.reason, change?.short)
    return oneLine(why === '' ? `Merge${of} on hold` : `On hold: ${why}`)
  }
  if (change !== undefined && change.state !== 'open') return null
  switch (errand.stands ?? undefined) {
    case 'settle':
      return null
    case 'queued':
      return queued()
    case 'conflict':
      return `Merges${of} once its conflict is settled`
    case 'stuck':
      return `Can’t bring${of === '' ? ' its' : `${of}’s`} branch up to date`
    case 'update':
      return `Bringing${of === '' ? ' its' : `${of}’s`} branch up to date`
    case 'behind':
      return `Waiting its turn to merge${of}`
    case 'ahead':
      return `Merges${of} after the merge ahead`
    case 'automerge':
      return `Auto-merges${of} once checks pass`
    case 'merge':
    case 'auto':
    case 'merging':
      return `Merging${of}`
    case 'enqueue':
      return `Going into the ${queue}${of === '' ? '' : `:${of}`}`
    // Landed: over, whoever its step's turn still has to say so to.
    case 'merged':
      return null
    case 'empty':
      return `No commits to merge${of}`
    case 'checks':
    case 'red':
      return `Merges${of} once checks pass`
    default:
      break
  }
  // Not read by the line yet: from the pull request as the card shows it.
  if (change?.queued === true) return queued()
  if (change?.conflicts === true) return `Merges${of} once its conflict is settled`
  const outcome = change?.checks?.outcome
  if (outcome === 'passed' || outcome === 'none')
    return way === 'merge_queue' || way === 'merge_train' ? `Going into the ${queue}${of === '' ? '' : `:${of}`}` : `Merges${of} next`
  return `Merges${of} once checks pass`
}

/** Where the merge line stands on a merge it carries on its own: waiting on checks, the queue, its turn, or merging. */
const CARRIED = new Set([
  'queued',
  'checks',
  'automerge',
  'merging',
  'merge',
  'auto',
  'enqueue',
  'update',
  'behind',
  'ahead',
  'wait',
  'merged',
])

const standsGoing = (stands: string): boolean => CARRIED.has(stands)

/**
 * Whether a kept merge goes on by itself: not on hold, what it waits for of its task come, no earlier step of its errand in
 * the way, and the line waiting on checks, the queue or its turn, or merging, or not at it yet.
 */
export const mergeGoes = (errand: ErrandRecord): boolean =>
  errand.tool === MERGE_TOOL &&
  !errand.paused &&
  errand.due !== false &&
  errand.blocked !== true &&
  (errand.stands == null || standsGoing(errand.stands))

/**
 * Why a kept merge of the pull request named (`#773`) can't go on, as its task's change card says it beside Merge: what holds
 * it, or what the line found in its way. Null where it goes on, or where its card says what is missing already (a draft).
 */
export const notMergedWords = (errand: ErrandRecord, short: string): string | null => {
  if (errand.tool !== MERGE_TOOL || mergeGoes(errand) || errand.blocked === true) return null
  if (!errand.paused) return errand.why ?? null
  const own = new RegExp(`(?:\\b(?:PR|MR|pull request) )?(?<![\\w#!])${short.replace(/[#!]/, '[#!]')}\\b`, 'g')
  const why = plainReason(errand.reason ?? null).replace(own, 'it')
  return why === '' ? 'Not merged: it’s on hold.' : `Not merged: ${why}.`
}

/**
 * Whether Althar carries a merge the person asked for of the card's own open pull request, with nothing in it theirs: it
 * goes on by itself (`mergeGoes`); and nothing on the pull request
 * itself before the person, whatever the line last read (it reads again only on its next sweep): its checks only running,
 * or its lead's commits going up on their own, or nothing at all. A conflict, a failed or cancelled check, a branch that
 * parted, or commits only the person pushes keep it theirs, as a pressed merge is held to the head they saw. Such a task is
 * under way, never in Needs you: nothing there asks the person anything.
 */
export const carriesMerge = (errands: ReadonlyArray<ErrandRecord>, change: ChangeSummary | null): boolean =>
  change !== null &&
  change.state === 'open' &&
  standingOf(change).blockers.every((one) => one.kind === 'running' || one.kind === 'going') &&
  errands.some(
    (errand) =>
      mergeGoes(errand) &&
      // Its own pull request, by its address, or the task's, which is the card's (`task:<slug>`).
      (sameUrl(errand.target, change.url) || errand.target.startsWith('task:')),
  )

/**
 * The one line a card has for its errands, or none: the merge of the pull request it shows first, then any other merge, then
 * the next step kept after. Nothing where it would only say what the chip and its checks say, or only a tool's name could say
 * it. `queueShown` where the card's own word says its pull request is in the merge queue already, as for one whose steps are
 * done (the window's `asMerging`).
 */
export const errandCardLines = (
  errands: ReadonlyArray<ErrandRecord>,
  change: CardChange | null,
  { queueShown = false }: { readonly queueShown?: boolean } = {},
): ReadonlyArray<string> => {
  // Its own pull request's, by its address, or its task's, while that names no pull request yet.
  const isOurs = (errand: ErrandRecord) => change !== null && (sameUrl(errand.target, change.url) || errand.target.startsWith('task:'))
  const rank = (errand: ErrandRecord) => (errand.tool !== MERGE_TOOL ? 2 : isOurs(errand) ? 0 : 1)
  // One after a step that isn't done says nothing: that step does.
  for (const errand of errands.filter((one) => one.tool !== MERGE_TOOL || one.blocked !== true).toSorted((a, b) => rank(a) - rank(b))) {
    const stuck = isOurs(errand) && !errand.paused && !mergeGoes(errand) ? (errand.why ?? null) : null
    const line =
      stuck !== null
        ? plainText(stuck.replace(/\.$/, ''))
        : errand.tool === MERGE_TOOL
          ? // Its own pull request goes unnamed, as the chip names it; another is named short, #773, and any other target not at all.
            mergeLine(
              errand,
              isOurs(errand) ? (change ?? undefined) : undefined,
              isOurs(errand) ? '' : (shortOfUrl(errand.target) ?? ''),
              queueShown,
            )
          : otherLine(errand)
    if (line !== null && line !== '') return [line]
    // What the card shows of its own pull request says where its merge stands: no other line stands in for it.
    if (errand.tool === MERGE_TOOL && isOurs(errand)) return []
  }
  return []
}

/** Any other step kept: what it does and what it waits for, in its agent's words or Althar's; nothing where neither has any. */
const otherLine = (errand: ErrandRecord): string | null => {
  if ((errand.says ?? '').trim() === '' && !SAID_TOOLS.has(errand.tool)) return null
  const what = stepWords(errand)
  if (errand.paused) return plainText(`${what} on hold`)
  // A wait already over isn't said, nor one of a kind Althar has no words for.
  const waits = errand.due === true ? '' : waitsWords({ ...errand, waits: errand.waits.filter(knownWait) })
  return plainText(waits === '' ? `${what} next` : `${what} ${waits}`)
}
