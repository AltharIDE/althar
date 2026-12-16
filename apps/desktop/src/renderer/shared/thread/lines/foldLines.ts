import type { CheckLogShown, ThreadItem } from '@althar/contracts'
import { words } from '@althar/words'

import { type Block, carriedOn, noticeText, type SettingChangeContent } from '../thread'

/*
 * What Althar did between two messages, as one quiet line. A thread's blocks
 * go in as they are worked out (thread.ts, rounds.ts), and each run of small
 * lines comes back as one block, which says what happened in a few words and
 * opens to the whole of it.
 *
 * A line folds only where this knows it went as it should: by its kind, or
 * by the sentence the runtime wrote. Anything else keeps its own place in the
 * open: a warning, a failure that didn't recover before the next message, an
 * errand on hold, what waits for an answer, and any sentence not known here.
 * A sentence the runtime words anew stands open again, and is never lost.
 */

type Notice = Extract<ThreadItem, { kind: 'notice' }>['content']
type ArrivalBlock = Extract<Block, { kind: 'arrival' }>
export type Act = keyof typeof words.app.conversation.systemLines.did

interface Link {
  readonly label: string
  readonly url: string
  readonly at?: number
}

/** What a line opens to: its sentence with what it is built on, the summary a compaction kept, or a setting with its Undo. */
export type LineMore =
  | {
      readonly kind: 'said'
      readonly text: string
      readonly links: ReadonlyArray<Link>
      readonly details?: string
      readonly logs?: ReadonlyArray<CheckLogShown>
    }
  | { readonly kind: 'summary'; readonly text: string }
  | { readonly kind: 'setting'; readonly change: SettingChangeContent }

/** One thing that happened. */
export interface Line {
  /** Its item's id, so a search or a link finds the block that holds it. */
  readonly id: string
  readonly act: Act
  /** What it was done to: #1571, v0.9.0, a model. */
  readonly on: ReadonlyArray<string>
  /** Where each of those is, for those that are links: which pull request it is, where two repositories each have a #12. */
  readonly links: ReadonlyArray<Link>
  /** How often the same news came, one after the other. */
  readonly times: number
  /** When, as an instant; null where its item is kept current and says only when it was made. */
  readonly at: string | null
  /** The one fact that goes with it where it is said on its own: how far the context went. */
  readonly note: string | null
  /** It goes on now, in words. */
  readonly going: string | null
  readonly more: LineMore | null
}

export interface LinesBlock {
  readonly kind: 'lines'
  readonly id: string
  readonly lines: ReadonlyArray<Line>
  /** What goes on now, at its end: the context compacting, the connection awaited. */
  readonly now: string | null
}

/** The kinds of block a small line is drawn as; a notice drawn any other way (an offer, a folder gone) isn't one. */
const SMALL = new Set(['divider', 'althar', 'compacted', 'arrival', 'setting', 'merge_line', 'work_step'])

/** A pull request as people say it, where words name one: #12, !12. */
const refIn = (said: string): string | undefined => /[#!]\d+/.exec(said)?.[0]
const refs = (said: string) => {
  const ref = refIn(said)
  return ref === undefined ? [] : [ref]
}

/**
 * The sentences the runtime writes of what went as it should, each with what it did and what to. Most hold more than a few
 * words can say, and open to the whole; one marked `whole` is all in its few words.
 */
const SAID: ReadonlyArray<{
  readonly is: RegExp
  readonly act: Act
  readonly on?: (found: RegExpExecArray) => ReadonlyArray<string>
  readonly whole?: true
}> = [
  { is: /^Lost the connection to (.+)\.$/, act: 'lost', on: (found) => [found[1] ?? ''], whole: true },
  { is: /^(.+) failed\. Trying again in .+\.$/, act: 'retried', on: (found) => [found[1] ?? ''] },
  { is: /^The connection is back\.$/, act: 'reconnected', whole: true },
  { is: /^What stopped it is gone: carrying on\.$/, act: 'carriedOn', whole: true },
  { is: /^Started again after its agent stopped on its own\.$/, act: 'startedAgain' },
  { is: /^Compacted .+’s context|^Compacted .+'s context/, act: 'compacted', whole: true },
  { is: /^Kept your errand\b/, act: 'kept' },
  { is: /^(?:.+ put )?(?:PR |MR )?[#!]\d+ (?:is )?in \S+ merge (?:queue|train) at /, act: 'queued', on: (found) => refs(found[0]) },
  { is: /^Auto-merge is on for .*?[#!]\d+/, act: 'willMerge', on: (found) => refs(found[0]) },
  { is: /^Merged (?:PR |MR )?[#!]\d+/, act: 'merged', on: (found) => refs(found[0]) },
  { is: /^Its task’s pull request is ([#!]\d+)/, act: 'found', on: (found) => refs(found[0]) },
  { is: /^Following (?:PR |MR )?([#!]\d+)/, act: 'followed', on: (found) => refs(found[0]) },
  { is: /^Pushed tag (\S+) to \S+\.$/, act: 'tagged', on: (found) => [found[1] ?? ''], whole: true },
  { is: /^Pushed the tag (\S+) on /, act: 'tagged', on: (found) => [found[1] ?? ''] },
  { is: /^Pushed (\S+|\d+ branches)\.$/, act: 'pushed', on: (found) => [found[1] ?? ''], whole: true },
  { is: /^Force-pushed to (.+)\.$/, act: 'forcePushed', on: (found) => [found[1] ?? ''], whole: true },
  { is: /^Approved .+ for .+ on (\S+): it goes on now/, act: 'approvedRun', on: (found) => [found[1] ?? ''] },
  { is: /^Published (\S+?)(?:: \S+)?\. Everyone who can see the repository/, act: 'published', on: (found) => [found[1] ?? ''] },
  {
    is: /^The lead resolved the conflict with .+(?:, and pushed .+|\. It goes up with Ship)\.$/,
    act: 'resolved',
  },
  { is: /^The lead fixed the checks on the merge(?:, and pushed .+|\. It goes up with Ship)\.$/, act: 'checksFixed' },
  { is: /^Model changed to (.+)\.$/, act: 'model', on: (found) => [found[1] ?? ''], whole: true },
  { is: /^Effort changed to (.+)\.$/, act: 'effort', on: (found) => [found[1] ?? ''], whole: true },
]

/** What a conflict or failed checks say after them where the lead has them; without it, they are the person's. */
const WITH_LEAD = /^The lead (?:is (?:resolving|fixing)|resolves|fixes) /

const readNotice = (content: Notice): { readonly act: Act; readonly on: ReadonlyArray<string>; readonly whole: boolean } | null => {
  const { title, description } = content
  if (content.source !== 'runtime' || content.severity !== 'info') return null
  if (content.task !== undefined || content.offer !== undefined || content.copy !== undefined) return null
  if (carriedOn(content)) return { act: 'restarted', on: [], whole: true }
  if (content.step !== undefined) {
    if (content.step.kind !== 'shipped' && content.step.kind !== 'merged') return null
    return { act: content.step.kind, on: [refIn(content.step.branch) ?? content.step.name], whole: false }
  }
  if (description !== null && WITH_LEAD.test(description)) {
    if (/ conflicts with /.test(title)) return { act: 'conflicted', on: refs(title), whole: false }
    if (/ failed\b.* on /.test(title)) return { act: 'checksTaken', on: [], whole: false }
  }
  for (const { is, act, on, whole } of SAID) {
    const found = is.exec(title)
    if (found !== null) return { act, on: on?.(found) ?? [], whole: whole === true }
  }
  return null
}

const bare = { links: [], times: 1, note: null, going: null, more: null } satisfies Partial<Line>

/** News from the code host, as its block has it: the latest of those that say the same, and how often it came. */
const arrivalLine = (block: ArrivalBlock): Line | null => {
  const { id, when: at, arrival, count: times } = block
  const name = refIn(arrival.where) ?? arrival.where
  const links = arrival.url === null ? [] : [{ label: name, url: arrival.url }]
  const whole = (text: string, logs?: ReadonlyArray<CheckLogShown>): LineMore => ({
    kind: 'said',
    text,
    links,
    ...(logs === undefined || logs.length === 0 ? {} : { logs }),
  })
  switch (arrival.kind) {
    case 'merged':
    case 'closed':
    case 'ready': {
      const text = words.app.conversation.systemLines.arrived[arrival.kind](arrival.from, arrival.where)
      return { ...bare, id, at, times, act: arrival.kind, on: [name], links, more: arrival.from === null ? null : whole(text) }
    }
    case 'checks': {
      const failed = (arrival.failed ?? 0) > 0
      const optional = arrival.optional ?? []
      const said = words.app.conversation.threadBlocks
      const about = said.checksSaid([
        ...(arrival.failing.length === 0 ? [] : [said.failing(arrival.failing)]),
        ...(optional.length === 0 ? [] : [said.optional(optional)]),
      ])
      return {
        ...bare,
        id,
        at,
        times,
        act: failed ? 'checksFailed' : 'checksPassed',
        on: [name],
        links,
        more: about === '' && arrival.logs.length === 0 ? null : whole(about, arrival.logs),
      }
    }
    default:
      return null
  }
}

const compactionLine = (id: string, at: string, content: Notice): Line => {
  const { status = 'completed', summary, error } = content.compaction ?? {}
  const kept = summary === undefined || summary === '' ? null : ({ kind: 'summary', text: summary } as const)
  switch (status) {
    case 'in_progress':
      return { ...bare, id, at, act: 'compacted', on: [], going: words.app.conversation.systemLines.compacting }
    case 'failed':
      // Why, in the agent's own words, is as long as they are: a row opens to it.
      return {
        ...bare,
        id,
        at,
        act: 'compactingFailed',
        on: [],
        more: error === undefined || error === '' ? null : { kind: 'said', text: error, links: [] },
      }
    case 'cancelled':
      return { ...bare, id, at, act: 'compactingStopped', on: [], more: kept }
    default:
      return { ...bare, id, at, act: 'compacted', on: [], note: content.description === '' ? null : content.description, more: kept }
  }
}

const isArrival = (block: { readonly kind: string }): block is ArrivalBlock => block.kind === 'arrival'

/** An item as a small line, where it is one that went as it should, or may yet be found to have. */
const lineOf = (item: ThreadItem): Line | null => {
  const { id, createdAt: at } = item
  switch (item.kind) {
    case 'merge_line': {
      const { rows } = item.content
      if (rows.length === 0 || rows.some((row) => row.state !== 'merged')) return null
      const links = rows.map((row) => ({ label: `#${row.number}`, url: row.url }))
      return { ...bare, id, at: null, act: 'merged', on: links.map((link) => link.label), links }
    }
    case 'setting': {
      if (item.content.state !== 'done') return null
      return {
        ...bare,
        id,
        at,
        act: 'setting',
        on: item.content.moves.map((move) => move.label),
        more: { kind: 'setting', change: item.content },
      }
    }
    case 'notice': {
      const { content } = item
      if (content.role === 'compacted') return compactionLine(id, at, content)
      const read = readNotice(content)
      if (read === null) return null
      const links = content.links ?? []
      const all = read.whole && content.description === null && content.details === undefined && !/\. Next: /.test(content.title)
      const logs = content.logs ?? []
      const compacted = read.act === 'compacted' ? /: (.+)\.$/.exec(content.title)?.[1] : undefined
      return {
        ...bare,
        id,
        at,
        act: read.act,
        on: read.on,
        links: links.filter((link) => read.on.includes(link.label)).map(({ label, url }) => ({ label, url })),
        note: compacted ?? null,
        more: all
          ? null
          : {
              kind: 'said',
              text: noticeText(content),
              links,
              ...(content.details === undefined ? {} : { details: content.details }),
              ...(logs.length === 0 ? {} : { logs }),
            },
      }
    }
    default:
      return null
  }
}

/** What a later line makes old news, so the summary leaves it out; the row for it stays. */
const OVER: Partial<Record<Act, ReadonlyArray<Act>>> = {
  compactingFailed: ['compacted'],
  checksFailed: ['checksPassed'],
  lost: ['reconnected', 'carriedOn'],
  retried: ['reconnected', 'carriedOn'],
  queued: ['merged'],
  willMerge: ['merged', 'queued'],
  conflicted: ['resolved'],
  checksTaken: ['checksFixed'],
  checksPassed: ['merged'],
  model: ['model'],
  effort: ['effort'],
}
/** Those said of one pull request, which only news of that same one makes old: two repositories can each have a #12. */
const OF_ONE = new Set<Act>(['checksFailed', 'checksPassed', 'queued', 'willMerge'])

/** Whether a later line is about every pull request this one is, by where each is; one whose address isn't known never matches. */
const sameOnes = (line: Line, later: Line): boolean =>
  line.links.length > 0 &&
  line.links.length >= line.on.length &&
  line.links.every(({ url }) => later.links.some((link) => link.url === url))

const isOver = (line: Line, after: ReadonlyArray<Line>): boolean => {
  const by = OVER[line.act]
  return (
    by !== undefined &&
    after.some((later) => by.includes(later.act) && later.going === null && (!OF_ONE.has(line.act) || sameOnes(line, later)))
  )
}

/** Why a compaction failed, in its agent's words, where that was the connection. */
const UNREACHED = /\bconnect|\bnetwork\b|\bECONN|\bENOTFOUND\b|\bETIMEDOUT\b/i

/**
 * Whether what went wrong came right before the next message; until then it stands in the open. Failed checks, once they
 * pass on the same pull request. A compaction, once one goes through, or where the lost connection was all that failed it
 * and is back: lost before it, its reason the connection, back after it.
 */
const cameRight = (line: Line, before: ReadonlyArray<Line>, after: ReadonlyArray<Line>): boolean => {
  switch (line.act) {
    case 'checksFailed':
      return isOver(line, after)
    case 'compactingFailed':
      return (
        isOver(line, after) ||
        (line.more?.kind === 'said' &&
          UNREACHED.test(line.more.text) &&
          before.findLast(({ act }) => act === 'lost' || BACK.has(act))?.act === 'lost' &&
          after.some(({ act }) => BACK.has(act)))
      )
    default:
      return true
  }
}
const BACK = new Set<Act>(['reconnected', 'carriedOn'])

/** A run of lines in the few words its line says: each thing once, with all it was done to, what is old news left out. */
export const summaryOf = ({ lines, now }: Pick<LinesBlock, 'lines' | 'now'>): string => {
  const said = words.app.conversation.systemLines
  const done = new Map<Act, { readonly on: Set<string>; times: number }>()
  lines.forEach((line, at) => {
    // What goes on now says itself, as a service that failed does with when it is tried again.
    if (line.going !== null || (line.act === 'retried' && now !== null)) return
    if (isOver(line, lines.slice(at + 1))) return
    // Placed by the last of it: merged in two goes, it says so once, at the second.
    const known = done.get(line.act) ?? { on: new Set<string>(), times: 0 }
    done.delete(line.act)
    for (const one of line.on) known.on.add(one)
    done.set(line.act, { on: known.on, times: known.times + 1 })
  })
  return done.size === 0 ? '' : said.sentence([...done].map(([act, { on, times }]) => said.did[act]([...on], times)))
}

/** One line in its own words, with the fact that goes with it. */
export const wordsOf = (line: Line): string => {
  const said = words.app.conversation.systemLines
  if (line.going !== null) return line.going
  const did = said.sentence([said.did[line.act](line.on, 1)])
  const noted = line.note === null || line.note === '' ? did : said.noted(did, line.note)
  return line.times > 1 ? said.noted(noted, said.times(line.times)) : noted
}

/**
 * A thread's blocks with each run of small lines as one. What didn't go as it should stays a block of its own, where it
 * stood. `waiting` is what the thread waits on now, in words, where its last lines are what led to it: the connection.
 */
export const foldLines = <B extends { readonly kind: string; readonly id: string }>(
  blocks: ReadonlyArray<B>,
  items: ReadonlyArray<ThreadItem>,
  waiting: string | null = null,
): ReadonlyArray<B | LinesBlock> => {
  if (!blocks.some((block) => SMALL.has(block.kind))) return blocks
  const byId = new Map(items.map((item) => [item.id, item]))
  const out: Array<B | LinesBlock> = []
  let run: Array<{ readonly block: B; readonly line: Line }> = []
  const close = () => {
    const [first] = run
    if (first === undefined) return
    // An agent's change to a setting, alone, is one short line already, with its Undo on it.
    if (run.length === 1 && first.line.act === 'setting') out.push(first.block)
    else {
      // A merge card is kept current where it was asked, so what it says now comes after what led to it.
      const lines = [...run.filter(({ line }) => line.at !== null), ...run.filter(({ line }) => line.at === null)].map(({ line }) => line)
      out.push({ kind: 'lines', id: first.block.id, lines, now: lines.findLast((line) => line.going !== null)?.going ?? null })
    }
    run = []
  }
  const flush = () => {
    const all = run
    run = []
    const lines = all.map(({ line }) => line)
    all.forEach((one, at) => {
      const { line } = one
      if (cameRight(line, lines.slice(0, at), lines.slice(at + 1))) run.push(one)
      else {
        close()
        out.push(one.block)
      }
    })
    close()
  }
  for (const block of blocks) {
    const item = SMALL.has(block.kind) ? byId.get(block.id) : undefined
    const line = isArrival(block) ? arrivalLine(block) : item === undefined ? null : lineOf(item)
    if (line !== null) run.push({ block, line })
    else {
      flush()
      out.push(block)
    }
  }
  flush()
  const last = out.at(-1)
  if (waiting !== null && last !== undefined && isLines(last) && last.now === null && last.lines.some((line) => AWAITED.has(line.act)))
    out[out.length - 1] = { ...last, now: waiting }
  return out
}

/** What a thread waits out: the connection lost, or the service failing. */
const AWAITED = new Set<Act>(['lost', 'retried'])

const isLines = (block: { readonly kind: string }): block is LinesBlock => block.kind === 'lines'
