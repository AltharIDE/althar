import type { CheckLogShown, ThreadItem } from '@althar/contracts'

import { itemOf, mergedAt } from './data'

/*
 * The small lines of a thread, read as what they are about. Each line is an
 * event: a few words of its own, and the story it belongs to (a connection
 * lost and back, a pull request on its way in, checks failed and fixed). A
 * story is said in one line that changes as it goes: what is happening now,
 * what came of it, or what it stopped on.
 *
 * The lab reads both from the runtime's words, which is enough to look at.
 * Built, the runtime would say them: each notice its story and where it
 * stands, beside the sentence it writes today (README.md).
 */

export type Kind = 'connection' | 'compaction' | 'merge' | 'release' | 'checks' | 'conflict' | 'ship' | 'setting'
/** Still going, over, or stopped on something that hasn't recovered. */
export type Stands = 'going' | 'over' | 'stuck'

/** The way on from what stopped, as its line offers it. */
export interface Way {
  readonly label: string
}

export interface Ev {
  readonly id: string
  /** The thread's item it is, which the block drawn for it goes by. */
  readonly item: string
  readonly at: number
  readonly kind: Kind
  /** Whose story it is in: the connection's, a pull request's. */
  readonly about: string
  /** What it did, for a line that counts events of a kind together. */
  readonly act: string
  /** What it did it to: a pull request's number, a version. */
  readonly on: string
  readonly stands: Stands
  /** A few words of its own, for a row. */
  readonly row: string
  /** While it is the story's last and the story goes on: what is happening. */
  readonly now?: string
  /** Where it stopped the story: what went wrong, whole. */
  readonly trouble?: string
  readonly ways?: ReadonlyArray<Way>
  /** The line as the runtime wrote it, with its links, its raw answer and its logs. */
  readonly full: string
  readonly links?: ReadonlyArray<{ readonly label: string; readonly url: string; readonly at?: number }>
  readonly details?: string
  readonly logs?: ReadonlyArray<CheckLogShown>
  /** The setting's change it is, which can be undone. */
  readonly undo?: boolean
}

export interface Story {
  readonly id: string
  readonly kind: Kind
  readonly events: ReadonlyArray<Ev>
  readonly stands: Stands
  readonly from: number
  readonly to: number
}

const numberIn = (text: string) => /#(\d+)/.exec(text)?.[1] ?? ''
const service = 'Claude'

const ofNotice = (item: Extract<ThreadItem, { kind: 'notice' }>): ReadonlyArray<Ev> => {
  const { title, description, links, details, logs, severity, compaction, step } = item.content
  const full = description === null || description === '' ? title : `${title} ${description}`
  const base = {
    id: item.id,
    item: item.id,
    at: Date.parse(item.createdAt),
    on: '',
    full,
    ...(links === undefined ? {} : { links }),
    ...(details === undefined ? {} : { details }),
    ...(logs === undefined ? {} : { logs }),
  }
  const number = numberIn(title)
  const pr = { about: `pull ${number}`, on: `#${number}` }
  if (item.content.role === 'compacted') {
    const status = compaction?.status ?? 'completed'
    const span = description ?? ''
    if (status === 'in_progress')
      return [
        {
          ...base,
          kind: 'compaction',
          about: item.id,
          act: 'compacting',
          stands: 'going',
          row: 'Compacting',
          now: 'Compacting the context',
        },
      ]
    if (status === 'failed')
      return [
        {
          ...base,
          kind: 'compaction',
          about: 'connection',
          act: 'nocompact',
          stands: 'over',
          row: 'Couldn’t compact the context',
          full: compaction?.error ?? title,
        },
      ]
    return [
      {
        ...base,
        kind: 'compaction',
        about: item.id,
        act: 'compacted',
        on: span,
        stands: 'over',
        row: 'Compacted the context',
        full: `The context went from ${span}.`,
        ...(compaction?.summary === undefined ? {} : { details: compaction.summary }),
      },
    ]
  }
  if (step?.kind === 'shipped') {
    const count = /(\d+) commits?/.exec(title)?.[0] ?? 'the work'
    return [{ ...base, kind: 'ship', ...pr, about: item.id, act: 'shipped', on: count, stands: 'over', row: `Shipped ${count}` }]
  }
  if (title.startsWith('Lost the connection')) {
    const tries = /attempt (\d+) of (\d+)/.exec(full)
    const now = tries === null ? `Reconnecting to ${service}` : `Reconnecting to ${service}, attempt ${tries[1]} of ${tries[2]}`
    return [{ ...base, kind: 'connection', about: 'connection', act: 'lost', stands: 'going', row: 'Lost the connection', now }]
  }
  if (title.startsWith('The connection is back'))
    return [{ ...base, kind: 'connection', about: 'connection', act: 'back', stands: 'over', row: 'Reconnected' }]
  if (title.startsWith('Couldn’t reach'))
    return [
      {
        ...base,
        kind: 'connection',
        about: 'connection',
        act: 'unreached',
        stands: 'stuck',
        row: 'Stopped trying',
        trouble: `Couldn’t reach ${service} after 10 attempts. The work waits where it was.`,
        ways: [{ label: 'Try again' }, { label: 'Switch model' }],
      },
    ]
  if (title.startsWith('Kept your errand'))
    return [
      {
        ...base,
        kind: 'merge',
        ...pr,
        act: 'kept',
        stands: 'going',
        row: `Kept for its turn`,
        now: `#${number} waits for its turn to merge`,
      },
    ]
  if (title.includes('merge queue at'))
    return [
      {
        ...base,
        kind: 'merge',
        ...pr,
        act: 'queued',
        stands: 'going',
        row: 'Joined main’s queue',
        now: `Merging #${number}, its checks are running`,
      },
    ]
  if (title.startsWith('Its task’s pull request'))
    return [
      {
        ...base,
        kind: 'merge',
        ...pr,
        act: 'found',
        stands: 'going',
        row: 'Its pull request opened',
        now: `#${number} waits for its turn to merge`,
      },
    ]
  if (title.includes('came back from'))
    return [
      {
        ...base,
        kind: 'merge',
        ...pr,
        act: 'sentback',
        stands: 'stuck',
        row: 'Came back from the queue',
        trouble: `#${number} came back from main’s queue: 2 checks failed, and no lead is on it.`,
        ways: [{ label: 'Have them fixed' }, { label: 'Queue it again' }],
      },
    ]
  if (title.startsWith('Pushed tag') || title.startsWith('Approved the') || title.startsWith('Published the')) {
    const version = /v\d+(?:\.\d+)+/.exec(title)?.[0] ?? ''
    const release = { ...base, kind: 'release' as const, about: `release ${version}`, on: version }
    if (title.startsWith('Pushed'))
      return [{ ...release, act: 'tagged', stands: 'going', row: 'Pushed the tag', now: `Releasing ${version}` }]
    if (title.startsWith('Approved'))
      return [{ ...release, act: 'approved', stands: 'going', row: 'Approved its run', now: `Releasing ${version}, its run is building` }]
    return [{ ...release, act: 'released', stands: 'over', row: 'Published it' }]
  }
  if (/checks? failed on/.test(title)) {
    const count = Number(/^(\d+)/.exec(title)?.[1] ?? 1)
    return [
      {
        ...base,
        kind: 'checks',
        about: `checks ${number}`,
        act: 'fixing',
        on: String(count),
        stands: 'going',
        row: 'The lead took them',
        now: `Fixing ${count} checks on #${number}`,
      },
    ]
  }
  if (title.startsWith('The lead fixed the checks'))
    return [{ ...base, kind: 'checks', about: `checks ${number}`, act: 'fixed', on: `#${number}`, stands: 'over', row: 'Pushed the fix' }]
  if (title.includes('conflicts with main'))
    return [
      {
        ...base,
        kind: 'conflict',
        about: `conflict ${number}`,
        act: 'conflicted',
        on: 'main',
        stands: 'going',
        row: 'Conflicted with main',
        now: 'Resolving a conflict with main',
      },
    ]
  if (title.startsWith('The lead resolved the conflict'))
    return [
      { ...base, kind: 'conflict', about: `conflict ${number}`, act: 'resolved', on: 'main', stands: 'over', row: 'Pushed the merge' },
    ]
  return severity === 'info'
    ? [{ ...base, kind: 'setting', about: item.id, act: 'other', on: title, stands: 'over', row: title }]
    : [{ ...base, kind: 'setting', about: item.id, act: 'other', on: title, stands: 'stuck', row: title, trouble: title }]
}

/** What an item of the thread says, as events; null for anything that isn't a system line. */
const eventsOfItem = (item: ThreadItem): ReadonlyArray<Ev> | null => {
  const base = { id: item.id, item: item.id, at: Date.parse(item.createdAt) }
  switch (item.kind) {
    case 'notice':
      return item.content.source === 'runtime' && item.content.offer === undefined ? ofNotice(item) : null
    case 'merge_line':
      return item.content.rows.flatMap((row): ReadonlyArray<Ev> => {
        const pr = { ...base, id: `${item.id}:${row.number}`, kind: 'merge' as const, about: `pull ${row.number}`, on: `#${row.number}` }
        const links = [{ label: `#${row.number}`, url: row.url }]
        if (row.state === 'merged')
          return [
            {
              ...pr,
              at: mergedAt(row.number),
              act: 'merged',
              stands: 'over',
              row: 'Merged',
              full: `#${row.number} ${row.title} is in main.`,
              links,
            },
          ]
        // Where it is on its way, the line the runtime says as it moves has it already.
        return []
      })
    case 'setting': {
      const move = item.content.moves[0]
      const label = move?.label ?? item.content.title
      return [
        {
          ...base,
          kind: 'setting',
          about: item.id,
          act: 'set',
          on: `${label.toLowerCase()} to ${move?.after ?? ''}`,
          stands: 'over',
          row: `Set ${label.toLowerCase()} to ${move?.after ?? ''}`,
          full: `${label} in kestrel, from ${move?.before ?? ''} to ${move?.after ?? ''}.`,
          undo: true,
        },
      ]
    }
    case 'arrival': {
      const { kind, where, failed, failing, logs, url } = item.content
      const number = numberIn(where)
      const links = url === null ? [] : [{ label: where, url }]
      if (kind === 'merged')
        return [
          {
            ...base,
            kind: 'merge',
            about: `pull ${number}`,
            on: `#${number}`,
            act: 'merged',
            stands: 'over',
            row: 'Merged',
            full: `${where} is in main.`,
            links,
          },
        ]
      if (kind !== 'checks') return null
      const count = failed ?? 0
      if (count === 0)
        return [
          {
            ...base,
            kind: 'checks',
            about: `checks ${number}`,
            on: `#${number}`,
            act: 'passed',
            stands: 'over',
            row: 'Its checks passed',
            full: `All ${item.content.passed ?? 0} checks passed on ${where}.`,
            links,
          },
        ]
      return [
        {
          ...base,
          kind: 'checks',
          about: `checks ${number}`,
          on: String(count),
          act: 'failed',
          stands: 'going',
          row: `${count} checks failed`,
          now: `${count} checks failed on #${number}`,
          full: `${failing.join(' and ')} failed on ${where}.`,
          links,
          logs,
        },
      ]
    }
    default:
      return null
  }
}

/** What a block of the thread says, where it is a system line. Its id is its item's. */
export const eventsOf = (block: { readonly id: string; readonly kind: string }): ReadonlyArray<Ev> | null => {
  const item = itemOf(block.id)
  return item === undefined || ['you', 'turn', 'round', 'waiting', 'card', 'question'].includes(block.kind) ? null : eventsOfItem(item)
}

/** Events as the stories they tell, in the order each last moved. One that is over starts again as the next line of its kind comes. */
export const storiesOf = (events: ReadonlyArray<Ev>): ReadonlyArray<Story> => {
  const open = new Map<string, { id: string; events: Array<Ev> }>()
  const all: Array<{ id: string; events: Array<Ev> }> = []
  for (const event of events.toSorted((a, b) => a.at - b.at)) {
    const was = open.get(event.about)
    const last = was?.events.at(-1)
    // What fails on the way back is part of the connection's story; what passes after a fix, of the checks'.
    const goesOn =
      last !== undefined &&
      (last.stands === 'going' ||
        (event.act === 'passed' && last.act === 'fixed') ||
        (last.act === 'nocompact' && was?.events[0]?.act === 'lost'))
    if (was !== undefined && goesOn) was.events.push(event)
    else {
      const fresh = { id: `story:${event.about}:${event.id}`, events: [event] }
      open.set(event.about, fresh)
      all.push(fresh)
    }
  }
  return all
    .map(({ id, events: told }): Story => {
      // Compacting that failed for the connection doesn't end its story.
      const last = told.at(-1)!
      const stands = last.act === 'nocompact' && told[0]!.act === 'lost' ? 'going' : last.stands
      return { id, kind: told[0]!.kind, events: told, stands, from: told[0]!.at, to: last.at }
    })
    .toSorted((a, b) => a.to - b.to)
}

/* ---- Words ------------------------------------------------------------ */

const MINUTE = 60_000
export const spanOf = (ms: number): string => {
  const minutes = Math.max(1, Math.round(ms / MINUTE))
  return minutes < 60 ? `${minutes} min` : `${Math.floor(minutes / 60)} h ${minutes % 60} min`
}
export const clock = (ms: number) => new Date(ms).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' })
const list = (names: ReadonlyArray<string>) =>
  names.length < 2 ? (names[0] ?? '') : `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`
const count = (n: number, one: string, many: string) => (n === 1 ? one : `${n} ${many}`)
export const capital = (text: string) => `${text.charAt(0).toUpperCase()}${text.slice(1)}`

/** What a story is doing now, where it goes on. */
export const nowOf = (story: Story): string | null =>
  story.stands === 'going' ? (story.events.findLast((event) => event.now !== undefined)?.now ?? null) : null

/** What came of a story that is over, as a clause: stories of a kind side by side are said as one. */
const outcome = (kind: Kind, stories: ReadonlyArray<Story>): string => {
  const on = [...new Set(stories.flatMap((story) => story.events.at(-1)?.on ?? []).filter((one) => one !== ''))]
  switch (kind) {
    case 'connection': {
      const away = stories.reduce((sum, story) => sum + story.to - story.from, 0)
      return stories.length === 1 ? `reconnected to ${service} after ${spanOf(away)}` : `reconnected to ${service} ${stories.length} times`
    }
    case 'compaction':
      return 'compacted the context'
    case 'merge':
      return `merged ${list(on)}`
    case 'release':
      return `released ${list(on)}`
    case 'checks': {
      const failed = stories
        .flatMap((story) => story.events.filter((event) => event.act === 'failed'))
        .reduce((sum, event) => sum + Number(event.on), 0)
      return failed === 0 ? 'checks passed' : `fixed ${count(failed, 'a check', 'checks')}`
    }
    case 'conflict':
      return 'resolved a conflict with main'
    case 'ship':
      return `shipped ${list(on)}`
    case 'setting':
      return stories
        .map((story) => (story.events[0]?.act === 'set' ? `set ${story.events[0].on}` : (story.events[0]?.row ?? '')))
        .join(', ')
  }
}
/** What came of one story. */
export const cameOf = (story: Story) => capital(outcome(story.kind, [story]))

/** What is news in itself goes first, as it came; what only kept things going after it. */
const WEIGHT: Readonly<Record<Kind, number>> = {
  release: 0,
  merge: 0,
  ship: 0,
  conflict: 1,
  checks: 2,
  setting: 3,
  connection: 4,
  compaction: 5,
}
export const isOutcome = (story: Story) => WEIGHT[story.kind] === 0

/** A line: what is over, and what goes on after it. */
export interface Words {
  readonly past: string
  readonly now: string | null
}

/** Stories in one line: what came of those over, the ones that matter most first, then what the rest are doing. */
export const tellStories = (stories: ReadonlyArray<Story>): Words => {
  const ended = stories.filter((story) => story.stands === 'over')
  // That checks passed goes without saying once the pull request is in.
  const merged = ended.some((story) => story.kind === 'merge')
  const over = ended.filter((story) => !(merged && story.events.every((event) => event.act === 'passed')))
  const kinds = [...new Set(over.map((story) => story.kind))].toSorted((a, b) => WEIGHT[a] - WEIGHT[b])
  const clauses = kinds.map((kind) =>
    outcome(
      kind,
      over.filter((story) => story.kind === kind),
    ),
  )
  const going = stories
    .flatMap((story) => nowOf(story) ?? [])
    .map((now, nth) => (nth === 0 ? now : `${now.charAt(0).toLowerCase()}${now.slice(1)}`))
  return {
    past: capital(clauses.join(', ')),
    now: going.length === 0 ? null : going.length > 2 ? `${going[0]}, and ${going.length - 1} more` : going.join(', '),
  }
}

/** Events in one line, as they came: those of a kind side by side counted as one. */
export const tellEvents = (events: ReadonlyArray<Ev>, going: boolean): Words => {
  const last = events.at(-1)
  const now = going ? (events.findLast((event) => event.now !== undefined)?.now ?? null) : null
  const told = now !== null && last?.now !== undefined ? events.slice(0, -1) : events
  const acts = [...new Set(told.map((event) => event.act))]
  const clauses = acts.map((act) => {
    const same = told.filter((event) => event.act === act)
    const on = list([...new Set(same.map((event) => event.on).filter((one) => one !== ''))])
    switch (act) {
      case 'kept':
        return `kept ${count(same.length, 'an errand', 'errands')}`
      case 'queued':
        return `queued ${on}`
      case 'found':
        return `found ${count(same.length, 'a pull request', 'pull requests')}`
      case 'merged':
        return `merged ${on}`
      case 'tagged':
        return `pushed ${on}`
      case 'approved':
        return 'approved its run'
      case 'released':
        return `published ${on}`
      case 'compacted':
        return 'compacted the context'
      case 'compacting':
        return 'started compacting'
      case 'nocompact':
        return 'couldn’t compact the context'
      case 'lost':
        return 'lost the connection'
      case 'back':
        return 'reconnected'
      case 'shipped':
        return `shipped ${on}`
      case 'failed':
        return `${on} checks failed`
      case 'fixing':
        return 'the lead took them'
      case 'fixed':
        return 'pushed a fix'
      case 'passed':
        return 'checks passed'
      case 'conflicted':
        return 'conflicted with main'
      case 'resolved':
        return 'resolved the conflict'
      case 'set':
        return `set ${on}`
      default:
        return same[0]?.row ?? ''
    }
  })
  return { past: capital(clauses.join(', ')), now }
}
