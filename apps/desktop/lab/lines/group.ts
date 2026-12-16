import type { Round, RoundBlock, WorkStep } from '../../src/renderer/shared/thread/rounds'
import type { Block, Part } from '../../src/renderer/shared/thread/thread'
import { took } from '../../src/renderer/shared/words/time'
import { itemOf } from './data'
import type { Direction } from './state'
import { type Ev, eventsOf, isOutcome, type Story, storiesOf, tellEvents, tellStories, type Words } from './story'

/*
 * A thread's blocks with its small lines grouped as a direction says. The
 * app's own blocks go in and come out, so its screens draw them: a group's
 * line goes as a block the app would draw an artifact for
 * (seams/ArtifactInThread), and what a turn holds goes in its work as a step
 * (seams/WorkedFor).
 */

export interface Group {
  readonly id: string
  readonly words: Words
  /** What it opens to: a row for each event (A), or for each story. */
  readonly events: ReadonlyArray<Ev> | null
  readonly stories: ReadonlyArray<Story>
  /**
   * line: between messages, opening to a list. story: one story, opening to
   * its steps. under: at the end of the turn before it. outcome: what came of
   * it, with nothing to open. trouble: what hasn't recovered, in the open.
   */
  readonly form: 'line' | 'story' | 'under' | 'outcome' | 'trouble'
  /** It comes right after an agent's answer, so it sits closer to it. */
  readonly after?: boolean
}

/** What a turn holds of what happened while it ran, and what its header says of it. */
export interface Held {
  readonly id: string
  readonly stories: ReadonlyArray<Story>
  readonly header: string | null
  /** In place of what the agent is doing, while this is what it waits on: '' where that is said elsewhere. */
  readonly now: string | null
}

type Any = Block | RoundBlock
type Entry = { readonly block: Any; readonly events: ReadonlyArray<Ev> | null }

const carried = (group: Group): Any => ({ kind: 'artifact', id: group.id, artifact: { ...group, taskId: group.id } }) as never
/** A carried group, back from the block it went as. */
export const groupIn = (artifact: unknown) => artifact as Group
export const heldIn = (step: unknown): Held | null => (step as { held?: Held } | null | undefined)?.held ?? null

const trouble = (story: Story): Group => ({
  id: `trouble:${story.id}`,
  words: { past: '', now: null },
  events: null,
  stories: [story],
  form: 'trouble',
})

/* ---- A turn and what happened while it ran, as one --------------------- */

/** What can happen to an agent at work without ending its turn. The rest is news, which starts the next. */
const MID_TURN = new Set(['lost', 'nocompact', 'back', 'unreached', 'compacting', 'compacted', 'set', 'kept'])
const isTurn = (block: Any | undefined): block is Round | Extract<Block, { kind: 'turn' }> =>
  block?.kind === 'turn' || block?.kind === 'round'
const isLive = (block: Any) => (block.kind === 'turn' || block.kind === 'round') && block.live

const startOf = (parts: ReadonlyArray<Part>) => itemOf(parts[0]?.id ?? '')?.createdAt
const endOf = (parts: ReadonlyArray<Part>) => itemOf(parts.at(-1)?.id ?? '')?.createdAt

/** A turn's work with what happened during it, and the turn that went on after it, where one did. */
const joined = (first: Any, held: Held | null, next: Any | null): Any => {
  const text = ''
  if (first.kind === 'turn') {
    const after = next?.kind === 'turn' ? next : null
    const steps = held === null ? [] : [{ kind: 'notice', id: held.id, text, tone: 'info', held } as Part]
    const parts = [...first.parts, ...(after?.parts ?? [])]
    const said = after === null ? first.said : after.said
    const from = startOf(parts)
    const to = after?.live === true || (after === null && first.live) ? new Date().toISOString() : endOf(parts)
    return {
      ...first,
      ...(after === null ? {} : { live: after.live, answering: after.answering, doing: after.doing, handed: after.handed }),
      parts,
      work: [...first.work, ...(after === null ? [] : first.said), ...steps, ...(after?.work ?? [])],
      said,
      took: from === undefined || to === undefined ? first.took : took(from, to),
    }
  }
  if (first.kind !== 'round') return first
  const after = next?.kind === 'round' ? next : null
  const steps = held === null ? [] : [{ kind: 'aside', id: held.id, text, held } as WorkStep]
  const parts = [...first.parts, ...(after?.parts ?? [])]
  // What it said last before it was cut off was a word on the way.
  const asStep = (said: Round['ack']): ReadonlyArray<WorkStep> =>
    said === null ? [] : [{ kind: 'message', id: said.id, text: said.text, pictures: [], files: [] }]
  const early = first.result !== null && first.result.id === first.parts[0]?.id
  const from = startOf(parts)
  const live = after?.live ?? first.live
  const to = live ? new Date().toISOString() : endOf(parts)
  return {
    ...first,
    live,
    parts,
    ...(after === null
      ? {}
      : {
          result: after.result,
          writing: after.writing,
          answered: after.answered,
          failed: after.failed,
          handed: after.handed,
          report: after.report,
        }),
    work: {
      id: first.work?.id ?? `work:${first.id}`,
      counts: first.work?.counts ?? '',
      spent: null,
      doing: (after ?? first).work?.doing ?? null,
      live,
      took: from === undefined || to === undefined ? (first.work?.took ?? '') : took(from, to),
      steps: [
        ...(after !== null && early ? asStep(first.result) : []),
        ...(first.work?.steps ?? []),
        ...(after === null || early ? [] : asStep(first.result)),
        ...steps,
        ...(after === null ? [] : asStep(after.ack)),
        ...(after?.work?.steps ?? []),
      ],
    },
  }
}

/** Turns cut by what happened to their agent, whole again, each with what happened in its work. */
const wholeTurns = (
  entries: ReadonlyArray<Entry>,
  says: (stories: ReadonlyArray<Story>) => string | null,
  waits = true,
): ReadonlyArray<Entry> => {
  const out: Array<Entry> = []
  for (let i = 0; i < entries.length; i++) {
    const entry = entries[i]!
    if (!isTurn(entry.block)) {
      out.push(entry)
      continue
    }
    let whole: Any = entry.block
    for (;;) {
      let j = i + 1
      const during: Array<Ev> = []
      while (j < entries.length && entries[j]!.events !== null && entries[j]!.events!.every((event) => MID_TURN.has(event.act))) {
        during.push(...entries[j]!.events!)
        j++
      }
      if (during.length === 0) break
      const next = entries[j]?.block
      const goesOn = isTurn(next)
      if (!goesOn && !(isLive(whole) && j >= entries.length)) {
        // Cut off for good: it worked until then, not until the last it said.
        if (during.some((event) => event.act === 'unreached')) whole = joined(whole, null, null)
        break
      }
      const stories = storiesOf(during)
      const going = stories.findLast((story) => story.stands === 'going' && story.kind !== 'merge')
      const held: Held = {
        id: `held:${during[0]!.id}`,
        stories,
        header: says(stories),
        now: goesOn || going === undefined ? null : waits ? tellStories([going]).now : '',
      }
      whole = joined(whole, held, goesOn ? next : null)
      i = goesOn ? j : j - 1
      if (!goesOn) break
    }
    out.push({ block: whole, events: null })
  }
  return out
}

/* ---- The directions ---------------------------------------------------- */

/** A group right after an answer. */
const closer = (block: Any): Any => (block.kind === 'artifact' ? carried({ ...groupIn(block.artifact), after: true } as Group) : block)

/** Turns left side by side once what cut them is told elsewhere, as one. */
const closed = (blocks: ReadonlyArray<Any>, cut: ReadonlySet<string>): ReadonlyArray<Any> => {
  const out: Array<Any> = []
  for (const block of blocks) {
    const last = out.at(-1)
    if (last !== undefined && isTurn(last) && isTurn(block) && cut.has(last.id)) out[out.length - 1] = joined(last, null, block)
    else out.push(block)
  }
  return out
}

/** Each stretch of lines between messages, through `make`; the rest as it is. */
const stretches = (entries: ReadonlyArray<Entry>, make: (events: ReadonlyArray<Ev>, after: Any | undefined) => ReadonlyArray<Any>) => {
  const out: Array<Any> = []
  let run: Array<Ev> = []
  let any = false
  const flush = () => {
    if (any) {
      const before = out.at(-1)
      const made = make(
        run.toSorted((a, b) => a.at - b.at),
        before,
      )
      const [first, ...rest] = made
      if (first !== undefined) out.push(isTurn(before) ? closer(first) : first, ...rest)
    }
    run = []
    any = false
  }
  for (const { block, events } of entries) {
    if (events === null) {
      flush()
      out.push(block)
    } else if (events.length > 0) {
      run.push(...events)
      any = true
    }
  }
  flush()
  return out
}

/** Every story of the thread, by its last event: where it stands open, or is said. */
const told = (entries: ReadonlyArray<Entry>) => storiesOf(entries.flatMap((entry) => entry.events ?? []))

export const grouped = <B extends Any>(blocks: ReadonlyArray<B>, dir: Direction): ReadonlyArray<B> => {
  if (dir === 'today') return blocks
  const entries: ReadonlyArray<Entry> = blocks.map((block) => ({ block, events: eventsOf(block) }))
  const all = told(entries)
  const stuck = all.filter((story) => story.stands === 'stuck')
  const inStuck = new Set(stuck.flatMap((story) => story.events.map((event) => event.id)))
  /** What stopped in this stretch stands open after it, with what led to it behind it, whatever the direction. */
  const troubles = (events: ReadonlyArray<Ev>, here: (story: Story) => boolean = () => true) =>
    stuck
      .filter((story) => here(story) && events.some((event) => event.id === story.events.at(-1)?.id))
      .map((story) => carried(trouble(story)))
  const calm = (events: ReadonlyArray<Ev>) => events.filter((event) => !inStuck.has(event.id))
  const lastId = entries.at(-1)?.block.id

  if (dir === 'a')
    return stretches(entries, (events) => {
      const rest = calm(events)
      const atEnd = events.some((event) => event.item === lastId)
      const going = atEnd && storiesOf(rest).some((story) => story.stands === 'going')
      return [
        ...(rest.length === 0
          ? []
          : [carried({ id: `a:${rest[0]!.id}`, words: tellEvents(rest, going), events: rest, stories: [], form: 'line' })]),
        ...troubles(events),
      ]
    }) as unknown as ReadonlyArray<B>

  if (dir === 'b') {
    const cut = new Set<string>()
    const drawn = stretches(entries, (events, before) => {
      const here = new Set(events.map((event) => event.id))
      const lines = [
        ...all
          .filter((story) => story.stands !== 'stuck' && here.has(story.events.at(-1)!.id))
          .map((story) => carried({ id: `b:${story.id}`, words: tellStories([story]), events: null, stories: [story], form: 'story' })),
        ...troubles(events),
      ]
      if (lines.length === 0 && before !== undefined && events.every((event) => MID_TURN.has(event.act))) cut.add(before.id)
      return lines
    })
    return closed(drawn, cut) as unknown as ReadonlyArray<B>
  }

  // Each event is told where its story last moved: a merge kept in one stretch and in by the next is the next's.
  const at = new Map(all.map((story) => [story.events.at(-1)!.id, story] as const))
  const movedIn = (events: ReadonlyArray<Ev>) =>
    events.flatMap((event) => at.get(event.id) ?? []).filter((story) => story.stands !== 'stuck')

  if (dir === 'c') {
    const whole = wholeTurns(entries, inHeader)
    const out: Array<Any> = []
    // What came after a turn goes in it too: its header says it, and its work holds it, while nobody has said anything since.
    for (const block of stretches(whole, (events) => {
      const stories = movedIn(events)
      return [
        ...(stories.length === 0
          ? []
          : [carried({ id: `c:${events[0]!.id}`, words: tellStories(stories), events: null, stories, form: 'under' })]),
        ...troubles(events),
      ]
    })) {
      const last = out.at(-1)
      const group = block.kind === 'artifact' ? groupIn(block.artifact) : null
      if (group?.form === 'under' && last !== undefined && worked(last)) {
        const said = [lower(group.words.past), group.words.now === null ? null : lower(group.words.now)]
          .filter((one) => one !== null && one !== '')
          .join(' · ')
        out[out.length - 1] = joined(last, { id: group.id, stories: group.stories, header: said, now: null }, null)
      } else out.push(block)
    }
    return out as unknown as ReadonlyArray<B>
  }

  if (dir === 'd') {
    const whole = wholeTurns(entries, () => null, false)
    return stretches(whole, (events) => {
      const over = movedIn(events).filter((story) => story.stands === 'over' && isOutcome(story))
      // What runs now, and what stopped, is on the composer's edge (seams/pinnedMerges).
      return over.length === 0
        ? []
        : [carried({ id: `d:${events[0]!.id}`, words: tellStories(over), events: null, stories: over, form: 'outcome' })]
    }) as unknown as ReadonlyArray<B>
  }

  const whole = wholeTurns(entries, inHeader)
  return stretches(whole, (events) => {
    // A merge on its way is the merging pill's, as it is today; it joins the line once it is in.
    const stories = movedIn(events).filter((story) => !(story.kind === 'merge' && story.stands === 'going'))
    return [
      ...(stories.length === 0
        ? []
        : [carried({ id: `e:${events[0]!.id}`, words: tellStories(stories), events: null, stories, form: 'line' })]),
      // So is one that came back: the thread scrolls on, and the composer's edge doesn't (seams/pinnedMerges).
      ...troubles(events, (story) => story.kind !== 'merge'),
    ]
  }) as unknown as ReadonlyArray<B>
}

/** What a turn's header says of what happened while it ran: what is over. An errand kept is its pull request's story, told once it's in. */
const inHeader = (stories: ReadonlyArray<Story>) => {
  const said = stories.filter((story) => story.kind !== 'merge' && story.stands === 'over')
  return said.length === 0 ? null : lower(tellStories(said).past)
}
const worked = (block: Any) => (block.kind === 'turn' && block.work.length > 0) || (block.kind === 'round' && block.work !== null)

const lower = (text: string) => `${text.charAt(0).toLowerCase()}${text.slice(1)}`

/** Every story of a thread's items that runs now or has stopped, for the composer's edge (D). */
export const onEdge = (ids: ReadonlyArray<string>) =>
  storiesOf(ids.flatMap((id) => eventsOf({ id, kind: '' }) ?? [])).filter((story) => story.stands !== 'over')
