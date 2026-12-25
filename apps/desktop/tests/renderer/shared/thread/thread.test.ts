import type { ThreadItem } from '@althar/contracts'
import { Delivery, PlanState, ToolKind, ToolState } from '@althar/ui/foundations'
import { setLocale } from '@althar/words'
import { afterEach, describe, expect, it } from 'vitest'

import {
  type Block,
  blocksOf,
  type StartingNow,
  startingOf,
  type ThreadSource,
  planStateOf,
  type Streamed,
  declinedWords,
  noticeWords,
  targetOf,
  toolKindOf,
  toolStateOf,
  verbFor,
  verbs,
} from '../../../../src/renderer/shared/thread/thread'
import {
  mergeItems,
  queuedOf,
  queueShown,
  readingLocallyOf,
  readingNow,
  releaseSending,
  sending,
} from '../../../../src/renderer/shared/items/items'
import { mergingIn } from '../../../../src/renderer/shared/merges/merging'
import { card, items, NOW } from '../../../fixtures'

const at = () => 'just now'

/** A thread's items, with its agent idle, in the fixtures' worktree. */
const source = (thread: ReadonlyArray<ThreadItem>, turnRunning = false) => ({ items: thread, turnRunning, worktree: '/w/kestrel' })

describe('an automation’s card in a thread', () => {
  it('stands as a block of its own, between turns, by its item', () => {
    const card = items.automation({}, 'ia1')
    const blocks = blocksOf(source([items.says('Here it is.'), card, items.says('Turn it on when you like.')]), new Map(), at)
    expect(blocks.map((block) => block.kind)).toEqual(['turn', 'automation', 'turn'])
    expect(blocks[1]).toMatchObject({ kind: 'automation', id: 'ia1', automation: { automationId: 'auto1', state: 'proposed' } })
  })
})

describe('a thread as blocks', () => {
  it('starts a fresh turn clock after two idle days before its first words arrive', () => {
    const old = { ...items.says('Earlier answer', 'codex'), createdAt: '2026-10-01T08:00:00.000Z' }
    const thread = { ...source([old], true), turnStarted: '2026-10-03T10:20:00.000Z' }
    const blocks = blocksOf(thread, new Map(), at, '2026-10-03T10:20:20.000Z')
    expect(blocks[0]).toMatchObject({ kind: 'turn', live: false, took: '0s' })
    expect(blocks[1]).toMatchObject({ kind: 'waiting', took: '20s' })
    const streaming = new Map([
      ['new', { agentId: 'codex', kind: 'agent_thought' as const, text: 'Starting now', sequence: 2, at: '2026-10-03T10:20:01.000Z' }],
    ])
    const heard = blocksOf(thread, streaming, at, '2026-10-03T10:20:20.000Z')
    expect(heard[0]).toMatchObject({ kind: 'turn', live: false })
    expect(heard[1]).toMatchObject({ kind: 'turn', live: true, took: '19s' })
  })
  it('separates deliveries and model changes from the same agent instead of counting the idle gap as work', () => {
    const old = {
      ...items.says('Earlier answer', 'codex'),
      id: 'old',
      turn: 'before',
      model: 'gpt-6.1-terra',
      createdAt: '2026-10-01T08:00:00.000Z',
    }
    const thought = {
      ...items.thinks('New work', 'codex'),
      id: 'new-thought',
      turn: 'after',
      model: 'gpt-6.1-sol',
      createdAt: '2026-10-03T10:20:00.000Z',
    }
    const answer = {
      ...items.says('New answer', 'codex'),
      id: 'new-answer',
      turn: 'after',
      model: 'gpt-6.1-sol',
      createdAt: '2026-10-03T10:20:20.000Z',
    }
    const blocks = blocksOf(source([old, thought, answer]), new Map(), at)
    expect(blocks).toHaveLength(2)
    expect(blocks[0]).toMatchObject({ kind: 'turn', model: 'gpt-6.1-terra' })
    expect(blocks[1]).toMatchObject({ kind: 'turn', model: 'gpt-6.1-sol', took: '20s' })
  })
  it('groups what one agent does in a row into one turn, and marks changes of scene', () => {
    const thread = [
      items.you('Add a retry'),
      items.thinks('Where is the call?'),
      items.tool({ locations: [{ path: '/w/kestrel/src/checkout.ts' }] }),
      items.says('Found it.'),
      items.notice({ source: 'runtime', title: 'Codex takes over.' }, null),
      items.says('Carrying on.', 'codex'),
      items.plan(
        [
          { content: 'Write the test', status: 'completed' },
          { content: 'Add the retry', status: 'in_progress' },
          { content: 'Ship', status: 'pending' },
        ],
        'codex',
      ),
      items.notice({ severity: 'warning', title: 'Context is filling up', description: 'Half left.' }, 'codex'),
      items.notice({ severity: 'error', title: 'Rate limited' }, 'codex'),
      items.notice({ source: 'runtime', severity: 'warning', title: 'Althar restarted.', description: 'The lead stopped with it.' }, null),
    ]
    const blocks = blocksOf(source(thread), new Map(), at)
    // The restart an earlier version noted isn't shown.
    expect(blocks.map((block) => block.kind)).toEqual(['you', 'turn', 'divider', 'turn'])
    const [you, first, divider, second] = blocks
    expect(you).toMatchObject({ text: 'Add a retry', delivery: Delivery.Delivered, at: 'just now' })
    if (first?.kind !== 'turn' || second?.kind !== 'turn') throw new Error('Expected turns')
    expect(first.parts.map((part) => part.kind)).toEqual(['thought', 'tool', 'message'])
    expect(first.parts[1]).toMatchObject({ toolKind: ToolKind.Read, verb: 'Read', target: 'src/checkout.ts', state: ToolState.Done })
    expect(divider).toMatchObject({ text: 'Codex takes over.' })
    expect(second.parts.map((part) => (part.kind === 'notice' ? [part.tone, part.text] : part.kind))).toEqual([
      'message',
      'plan',
      ['warning', 'Context is filling up Half left.'],
      ['error', 'Rate limited'],
    ])
    expect(second.parts[1]).toMatchObject({
      steps: [
        { label: 'Write the test', state: PlanState.Done },
        { label: 'Add the retry', state: PlanState.Queued },
        { label: 'Ship', state: PlanState.Queued },
      ],
    })
  })

  it('shows text still streaming in place of what the store has, until the store catches up', () => {
    const message = items.says('Hel')
    const live = (text: string): Streamed => ({
      kind: 'agent_message',
      agentId: 'claude-code',
      text,
      sequence: 1,
      at: '2026-09-30T12:00:00.000Z',
    })
    const shown = (text: string) => {
      const [turn] = blocksOf(source([message]), new Map([[message.id, live(text)]]), at)
      return turn?.kind === 'turn' && turn.parts[0]?.kind === 'message' ? turn.parts[0].text : undefined
    }
    expect(shown('Hello')).toBe('Hello')
    expect(shown('H')).toBe('Hel')
  })

  it('shows a message from its first words, before the window has read it, under the agent writing it', () => {
    const thread = source([items.you('Go'), items.says('Looking.')], true)
    const streaming = new Map<string, Streamed>([
      ['unread', { kind: 'agent_message', agentId: 'claude-code', text: 'Found the call', sequence: 1, at: '2026-09-30T12:00:00.000Z' }],
      ['thinking', { kind: 'agent_thought', agentId: 'codex', text: 'Hmm', sequence: 1, at: '2026-09-30T12:00:01.000Z' }],
    ])
    const blocks = blocksOf(thread, streaming, at)
    expect(blocks.map((block) => (block.kind === 'turn' ? [block.agentId, block.parts.map((part) => part.kind)] : block.kind))).toEqual([
      'you',
      ['claude-code', ['message', 'message']],
      ['codex', ['thought']],
    ])
  })

  it('says where a message stands with the lead, and leaves what waits behind a running turn to the composer', () => {
    const thread = [
      items.you('next', { state: 'queued', interrupting: false }),
      items.you('now', { state: 'queued', interrupting: true }),
      items.you('dropped', { state: 'withdrawn', interrupting: false }),
      items.you('old', null),
    ]
    const shown = (turnRunning: boolean, queue?: boolean) =>
      blocksOf({ ...source(thread), turnRunning, ...(queue === undefined ? {} : { queue }) }, new Map(), at).flatMap((block) =>
        block.kind === 'you' ? [[block.text, block.delivery]] : [],
      )
    expect(shown(false)).toEqual([
      ['next', Delivery.Queued],
      ['now', Delivery.Interrupting],
      ['old', Delivery.Delivered],
    ])
    expect(shown(true)).toEqual([
      ['now', Delivery.Interrupting],
      ['old', Delivery.Delivered],
    ])
    // With no agent to take it, what waits is in the queue too.
    expect(shown(false, true)).toEqual(shown(true))
  })

  it('keeps an idle send in the thread through acceptance, claim, and delivery, while later sends wait', () => {
    const sent = sending([], { text: 'Hello', queued: false, interrupting: false })
    const optimistic = sent.items[0]!
    const stored = { ...items.you('Hello', { state: 'queued', interrupting: false }), id: 'stored', sequence: 1 }
    const claimed = { ...stored, input: { state: 'queued' as const, interrupting: false, claimed: true } }
    const delivered = { ...stored, input: { state: 'delivered' as const, interrupting: false } }
    const states = [
      { item: optimistic, session: null, sending: true, accepting: 'now' as const },
      { item: stored, session: null, sending: false, accepting: 'now' as const },
      { item: stored, session: { turnRunning: false, held: false, state: 'starting' }, sending: false, accepting: 'now' as const },
      { item: claimed, session: { turnRunning: true, held: true, state: 'active' }, sending: false, accepting: 'queued' as const },
      { item: delivered, session: { turnRunning: true, held: true, state: 'active' }, sending: false, accepting: 'queued' as const },
    ]
    mergeItems(sent.items, [stored])
    for (const state of states) {
      const queue = queueShown(state.session, state.sending, state.accepting, [state.item])
      const reading = readingNow(state.session, state.sending, false, state.accepting)
      const readingLocally = readingLocallyOf(state.session, state.accepting)
      expect(queuedOf([state.item], queue, readingLocally)).toEqual([])
      expect(
        blocksOf(
          { ...source([state.item]), turnRunning: state.session?.turnRunning ?? false, queue, reading, readingLocally },
          new Map(),
          at,
        ),
      ).toContainEqual(expect.objectContaining({ kind: 'you', text: 'Hello', delivery: Delivery.Delivered }))
    }
    const waiting = items.you('Later', { state: 'queued', interrupting: false })
    expect(queuedOf([claimed, waiting], true).map((item) => item.text)).toEqual(['Later'])
    expect(queueShown(null, false, 'queued')).toBe(true)
    expect(readingNow(null, false, true, 'now')).toBe(false)
    expect(readingLocallyOf(null, 'now', true)).toBe(false)
    expect(readingLocallyOf(null, 'queued')).toBe(false)
    expect(readingLocallyOf({ turnRunning: false }, 'now')).toBe(false)
    expect(queuedOf([waiting], true, true)).toHaveLength(1)
    releaseSending(sent.id)
    expect(queuedOf([stored], true, true)).toHaveLength(1)
    expect(queueShown(null, true, 'now', [stored])).toBe(true)
  })

  it('runs a plan step and a tool call only while their turn does', () => {
    const running = [items.plan([{ content: 'Test', status: 'in_progress' }]), items.tool({ status: 'in_progress' })]
    const [turn] = blocksOf(source(running, true), new Map(), at)
    expect(
      turn?.kind === 'turn' &&
        turn.parts.map((part) =>
          part.kind === 'plan' ? part.steps[0]?.state : part.kind === 'tool' ? [part.verb, part.state] : undefined,
        ),
    ).toEqual([PlanState.Running, ['Reading', ToolState.Running]])
    const [stopped] = blocksOf(source(running), new Map(), at)
    expect(stopped?.kind === 'turn' && stopped.parts[1]).toMatchObject({ verb: 'Read', state: ToolState.Cancelled })
  })

  it('says one of Althar’s own tools in plain words, never by its raw name', () => {
    const call = (status: string, title = 'mcp__althar__propose_plan') => items.tool({ title, toolKind: 'other', status })
    const part = (status: string, running: boolean, title?: string) => {
      const [turn] = blocksOf(source([call(status, title)], running), new Map(), at)
      return turn?.kind === 'turn' ? turn.parts[0] : undefined
    }
    // OpenCode names them althar_<tool>.
    expect(part('completed', false, 'althar_propose_plan')).toMatchObject({ verb: 'Planned', target: 'the task' })
    expect(part('in_progress', true)).toMatchObject({ verb: 'Planning', target: 'the task' })
    expect(part('completed', false)).toMatchObject({ verb: 'Planned', target: 'the task' })
    expect(part('failed', false)).toMatchObject({ verb: 'Plan', target: 'the task' })
  })

  it('takes no turn before Althar carried the step on after a restart, or what the agent read since, for the one running', () => {
    const earlier = [items.says('Reading.'), items.tool({ status: 'completed' })]
    const live = (thread: ReadonlyArray<ThreadItem>) =>
      blocksOf(source(thread, true), new Map(), at).flatMap((block) => (block.kind === 'turn' && block.live ? [block.id] : []))
    expect(live(earlier)).toHaveLength(1)
    // Started again after a restart, the turn running has said nothing yet.
    expect(
      live([...earlier, items.notice({ source: 'runtime', title: 'Althar restarted; the step carried on from here.' }, null)]),
    ).toEqual([])
    expect(live([...earlier, items.you('And the docs.')])).toEqual([])
    // What waits to interrupt it leaves it running.
    expect(live([...earlier, items.you('Stop.', { state: 'queued', interrupting: true })])).toHaveLength(1)
  })
})

describe('the wait for a reply', () => {
  const after = (seconds: number) => new Date(Date.parse(NOW) + seconds * 1000).toISOString()
  const kinds = (blocks: ReadonlyArray<Block>) =>
    blocks.map((block) => (block.kind === 'turn' ? `turn${block.live ? ', live' : ''}` : block.kind))

  it('holds where the reply starts while the agent has said nothing since it was asked, and leaves the reply before it over', () => {
    const thread = [items.you('Why is it slow?'), items.says('The index is missing.'), items.you('Add it, then.')]
    const waited = (seconds: number) => blocksOf({ ...source(thread, true), turnStarted: NOW }, new Map(), at, after(seconds))
    expect(kinds(waited(1))).toEqual(['you', 'turn', 'you', 'waiting'])
    // Its time and what it said are the reply's own still, with nothing of it at work.
    expect(waited(1)[1]).toMatchObject({ live: false, took: '0s', doing: null, said: [{ kind: 'message', text: 'The index is missing.' }] })
    // Seconds once they are worth saying, then that it's longer than usual.
    expect(waited(1).at(-1)).toEqual({ kind: 'waiting', id: 'waiting', took: null, slow: false, starting: null })
    expect(waited(12).at(-1)).toMatchObject({ took: '12s', slow: false })
    expect(waited(34).at(-1)).toMatchObject({ took: '34s', slow: true })
    // Between turns, nothing is waited for.
    expect(kinds(blocksOf(source(thread), new Map(), at))).toEqual(['you', 'turn', 'you'])
  })

  it('names the step a slow start is on once it has gone on a few seconds, and says nothing of a quick one', () => {
    const next = items.you('Next')
    const starting = (step: StartingNow['step'], servers?: StartingNow['servers']): StartingNow => ({
      step,
      began: NOW,
      agentName: 'Codex',
      ...(servers === undefined ? {} : { servers }),
    })
    const line = (now: StartingNow | null, seconds: number) =>
      blocksOf({ ...source([next], true), turnRunning: false, reading: true, starting: now }, new Map(), at, after(seconds)).at(-1)
    // A quick start never shows its steps.
    expect(line(starting('sign_in'), 2)).toMatchObject({ kind: 'waiting', starting: null })
    expect(line(null, 20)).toMatchObject({ starting: null })
    // Then the step it is on, in words, replaced as the start moves on.
    expect(line(starting('agent'), 3)).toMatchObject({ starting: 'Starting Codex' })
    expect(line(starting('sign_in'), 5)).toMatchObject({ starting: 'Signing in to Codex' })
    expect(line(starting('servers', { total: 6 }), 6)).toMatchObject({ starting: 'Loading 6 MCP servers' })
    expect(line(starting('servers', { total: 6, waiting: ['sentry'] }), 9)).toMatchObject({ starting: 'Waiting for the sentry MCP server' })
    expect(line(starting('session'), 10)).toMatchObject({ starting: 'Opening the session' })
    // A step a newer home names, which this client doesn't know, says only that the agent starts.
    expect(line(starting('unknown'), 10)).toMatchObject({ starting: 'Starting Codex' })
  })

  it('names a start as its own agent’s, a replacement’s where a switch is still starting it', () => {
    const own = { step: 'agent' as const, began: NOW }
    expect(startingOf({ agentName: 'Codex', starting: own })).toMatchObject({ agentName: 'Codex' })
    expect(startingOf({ agentName: 'Codex', starting: { ...own, agentName: 'Claude Code' } })).toMatchObject({ agentName: 'Claude Code' })
    expect(startingOf({ agentName: 'Codex' })).toBeNull()
  })

  it('gives its place to the first words, a thought or a call, whichever comes first', () => {
    const thread = [items.you('Add it.')]
    const first = (streamed: Streamed) => kinds(blocksOf(source(thread, true), new Map([['unread', streamed]]), at))
    expect(first({ kind: 'agent_message', agentId: 'claude-code', text: 'On it', sequence: 1, at: NOW })).toEqual(['you', 'turn, live'])
    expect(first({ kind: 'agent_thought', agentId: 'claude-code', text: 'Hm', sequence: 1, at: NOW })).toEqual(['you', 'turn, live'])
    expect(kinds(blocksOf(source([...thread, items.tool({ status: 'in_progress' })], true), new Map(), at))).toEqual(['you', 'turn, live'])
  })

  it('counts from when it was sent, through the agent’s start, and from when its turn started where it waited behind one', () => {
    const waiting = (thread: ReadonlyArray<ThreadItem>, extra: Partial<ThreadSource>) =>
      blocksOf({ ...source(thread, true), ...extra }, new Map(), at, after(65)).at(-1)
    // Sent with nothing to wait behind, it counts from then: while the agent starts, and once its turn has.
    const next = items.you('Next')
    expect(waiting([next], { turnRunning: false, reading: true })).toMatchObject({ kind: 'waiting', took: '1m 5s', slow: true })
    expect(waiting([next], { turnStarted: after(60) })).toMatchObject({ took: '1m 5s' })
    // Sent while a turn was at work, and read after it, it counts from when the turn on it started.
    const behind = [items.you('First'), { ...items.says('Still on the first'), createdAt: after(30) }, next]
    expect(waiting(behind, { turnStarted: after(60) })).toMatchObject({ kind: 'waiting', took: '5s', slow: false })
    // Where the turn heard of is the one before, from the message; where none is heard of yet, uncounted.
    expect(waiting(behind, { turnStarted: after(-600) })).toMatchObject({ took: '1m 5s', slow: true })
    expect(waiting(behind, { turnStarted: null })).toMatchObject({ took: null, slow: false })
  })

  it('lets go of the wait once a turn ended on what was asked with nothing said, but not of what is still on its way', () => {
    const thread = [items.you('Go'), items.says('Done.'), items.you('And the docs?')]
    const between = (turnEnded: string | null) => kinds(blocksOf({ ...source(thread), reading: true, turnEnded }, new Map(), at))
    // A turn ended on it since it was sent, interrupted before its first word or done without one: nothing is waited for.
    expect(between(after(5))).toEqual(['you', 'turn', 'you'])
    // The last turn ended before it, or none is heard of yet: it is still to be read.
    expect(between(after(-5))).toEqual(['you', 'turn', 'you', 'waiting'])
    expect(between(null)).toEqual(['you', 'turn', 'you', 'waiting'])
    // While a turn runs on it, it is waited on whatever ended before.
    expect(kinds(blocksOf({ ...source(thread, true), turnEnded: after(5) }, new Map(), at))).toEqual(['you', 'turn', 'you', 'waiting'])
    // Still on its way, queued in the store or the window's copy as it is sent, it is waited on however long ago it was sent.
    const queued = [
      items.you('Go'),
      items.says('Done.'),
      { ...items.you('And the docs?', { state: 'queued', interrupting: false }), createdAt: after(-60) },
    ]
    expect(kinds(blocksOf({ ...source(queued), reading: true, turnEnded: after(5) }, new Map(), at))).toEqual([
      'you',
      'turn',
      'you',
      'waiting',
    ])
    const sent = sending([items.you('Go'), items.says('Done.')], { text: 'And the docs?', queued: false, interrupting: false }).items
    const later = new Date(Date.now() + 60_000).toISOString()
    expect(kinds(blocksOf({ ...source(sent), reading: true, turnEnded: later }, new Map(), at))).toEqual(['you', 'turn', 'you', 'waiting'])
  })

  it('lets go of the wait once the person stopped the turn on what was asked, whatever session starts next', () => {
    const stop = items.notice({ source: 'runtime', role: 'interrupted', title: 'Interrupted by you.' }, null)
    const thread = [items.you('Go'), items.says('Done.'), items.you('.'), stop]
    // A new session starting, which knows of no turn ended: what was stopped isn't waited on, however long ago.
    expect(kinds(blocksOf({ ...source(thread), reading: true, turnEnded: null }, new Map(), at, after(62_000)))).toEqual([
      'you',
      'turn',
      'you',
      'interrupted',
    ])
    // Asked again since, the new ask is waited on.
    expect(kinds(blocksOf({ ...source([...thread, items.you('Again')]), reading: true }, new Map(), at))).toEqual([
      'you',
      'turn',
      'you',
      'interrupted',
      'you',
      'waiting',
    ])
  })

  it('has what waits after the last reply asked as the agent starts to read it, and queued where nothing will', () => {
    const thread = [items.you('Go'), items.says('Done.'), items.you('And the docs?', { state: 'queued', interrupting: false })]
    const shown = (reading: boolean) => blocksOf({ ...source(thread), reading }, new Map(), at)
    expect(kinds(shown(true))).toEqual(['you', 'turn', 'you', 'waiting'])
    expect(shown(true)[2]).toMatchObject({ delivery: Delivery.Delivered })
    expect(kinds(shown(false))).toEqual(['you', 'turn', 'you'])
    expect(shown(false)[2]).toMatchObject({ delivery: Delivery.Queued })
    // Interrupting, it says so, read or not.
    const now = [items.you('Go'), items.says('Done.'), items.you('Stop', { state: 'queued', interrupting: true })]
    expect(blocksOf({ ...source(now), reading: true }, new Map(), at)[2]).toMatchObject({ delivery: Delivery.Interrupting })
  })

  it('says not sent of what no agent is on its way to read in the thread, never waited on, until it is sent again', () => {
    // Its lead couldn't start: an interrupting message as a queued one shown in the thread, neither with a wait after it.
    for (const interrupting of [false, true]) {
      const thread = [
        items.you('Go'),
        items.says('Done.'),
        items.you('my message not sending', { state: 'queued', interrupting, unsent: true }),
      ]
      const shown = blocksOf({ ...source(thread), reading: false, queue: false }, new Map(), at)
      expect(kinds(shown)).toEqual(['you', 'turn', 'you'])
      expect(shown[2]).toMatchObject({ delivery: Delivery.NotSent })
      // Sent again, it is on its way at once.
      const again = blocksOf({ ...source(thread), reading: true, resending: true }, new Map(), at)
      expect(again[2]).toMatchObject({ delivery: interrupting ? Delivery.Interrupting : Delivery.Delivered })
    }
    // One the composer's queue shows stays there, where it can be edited, as before.
    const queued = [items.you('Go'), items.says('Done.'), items.you('Edit me', { state: 'queued', interrupting: false, unsent: true })]
    expect(kinds(blocksOf({ ...source(queued), reading: false, queue: true }, new Map(), at))).toEqual(['you', 'turn'])
    // An interrupting one is in the thread even then, not sent, never with a spinner.
    const now = [items.you('Go'), items.says('Done.'), items.you('Sent now', { state: 'queued', interrupting: true, unsent: true })]
    expect(blocksOf({ ...source(now), reading: false, queue: true }, new Map(), at)[2]).toMatchObject({ delivery: Delivery.NotSent })
  })

  it('says what its failed turn held for the person waits for them, where it sits, never in the queue nor waited on', () => {
    const thread = [
      items.you('Go'),
      items.says('Done.'),
      items.you('Push the fix to main.', { state: 'queued', interrupting: false, held: true }),
      items.says('Fine, from a socket.'),
    ]
    // Behind a turn running, or with the agent reading, it stays where it is, saying so: nothing but the person's word sends it.
    for (const reading of [false, true]) {
      const shown = blocksOf({ ...source(thread), reading, queue: true }, new Map(), at)
      expect(kinds(shown)).toEqual(['you', 'turn', 'you', 'turn'])
      expect(shown[2]).toMatchObject({ delivery: Delivery.Held, text: 'Push the fix to main.' })
    }
    expect(queuedOf(thread, true)).toEqual([])
  })

  it('waits on what the coordinator passed on, and on what opens the thread from outside it, but not on what waits behind a turn', () => {
    const passed = items.notice({ source: 'runtime', title: 'From the coordinator:', description: 'Ship it.', role: 'relayed' }, null)
    expect(kinds(blocksOf(source([items.says('Done.'), passed], true), new Map(), at))).toEqual(['turn', 'divider', 'waiting'])
    // Any other line of Althar's is no ask: the turn before it runs on.
    const news = items.notice({ source: 'runtime', title: 'Codex takes over.' }, null)
    expect(kinds(blocksOf(source([items.you('Go'), items.says('On it.'), news], true), new Map(), at))).toEqual([
      'you',
      'turn, live',
      'divider',
    ])
    // A task's request opens its thread above its items: the lead's first turn answers it.
    expect(kinds(blocksOf({ ...source([], true), openedAt: NOW }, new Map(), at))).toEqual(['waiting'])
    expect(kinds(blocksOf({ ...source([items.says('On it.')], true), openedAt: NOW }, new Map(), at))).toEqual(['turn, live'])
    // What waits behind the turn, or interrupts it, isn't read yet: the turn runs on.
    const running = [items.you('Go'), items.tool({ status: 'in_progress' })]
    expect(
      kinds(blocksOf(source([...running, items.you('Then this', { state: 'queued', interrupting: false })], true), new Map(), at)),
    ).toEqual(['you', 'turn, live'])
    expect(kinds(blocksOf(source([...running, items.you('Stop', { state: 'queued', interrupting: true })], true), new Map(), at))).toEqual([
      'you',
      'turn, live',
      'you',
    ])
  })
})

describe('work, folded', () => {
  const later = (item: ThreadItem, seconds: number): ThreadItem => ({
    ...item,
    createdAt: new Date(Date.parse(item.createdAt) + seconds * 1000).toISOString(),
  })
  const counts = (block: Block | undefined) =>
    block?.kind === 'turn' ? { work: block.work.map((part) => part.kind), said: block.said.map((part) => part.kind) } : undefined

  it('folds a turn under how long it worked, all but its last message', () => {
    const thread = [
      items.you('Why is it slow?'),
      items.says('Looking.'),
      items.tool(),
      later(items.tool({ title: 'Run tests', toolKind: 'execute', command: 'npm test' }), 30),
      later(items.says('The index is missing.'), 125),
      later(items.notice({ severity: 'warning', title: 'Context is filling up' }), 125),
    ]
    const [, turn] = blocksOf(source(thread), new Map(), at)
    expect(turn).toMatchObject({ live: false, took: '2m 5s', doing: null })
    expect(counts(turn)).toEqual({ work: ['message', 'tool', 'tool', 'notice'], said: ['message'] })
    // A turn that only spoke has nothing to fold; one that said nothing folds whole.
    expect(counts(blocksOf(source([items.says('Hi.')]), new Map(), at)[0])).toEqual({ work: [], said: ['message'] })
    expect(counts(blocksOf(source([items.tool(), items.thinks('Hm')]), new Map(), at)[0])).toEqual({ work: ['tool', 'thought'], said: [] })
  })

  it('leaves out of the fold an error that ended a turn, and only one that ended it', () => {
    const failed = items.notice({ severity: 'error', title: "OpenCode couldn't answer.", description: 'Endpoint is unavailable.' })
    expect(counts(blocksOf(source([failed]), new Map(), at)[0])).toEqual({ work: [], said: ['notice'] })
    expect(counts(blocksOf(source([items.says('Looking.'), items.tool(), failed]), new Map(), at)[0])).toEqual({
      work: ['tool'],
      said: ['message', 'notice'],
    })
    // Said after the error, the agent carried on: the error folds with the work.
    expect(counts(blocksOf(source([items.tool(), failed, items.says('Done after all.')]), new Map(), at)[0])).toEqual({
      work: ['tool', 'notice'],
      said: ['message'],
    })
    // A warning that ends a turn folds as before.
    const warned = items.notice({ severity: 'warning', title: 'Context is filling up' })
    expect(counts(blocksOf(source([items.says('Hi.'), warned]), new Map(), at)[0])).toEqual({ work: ['notice'], said: ['message'] })
  })

  it('folds a running turn too, saying how long it has worked so far and what it is doing now', () => {
    const thread = [
      items.you('Go'),
      items.says('I’ll look at the call.'),
      items.tool({ status: 'in_progress', locations: [{ path: '/w/kestrel/src/a.ts' }] }),
    ]
    const [, turn] = blocksOf(source(thread, true), new Map(), at, '2026-09-29T12:01:12.000Z')
    // What it said on the way is its work, with its steps; what it does now is its latest step, as it runs.
    expect(turn).toMatchObject({ live: true, took: '1m 12s', doing: { tool: ToolKind.Read, text: 'Reading src/a.ts' } })
    expect(counts(turn)).toEqual({ work: ['message', 'tool'], said: [] })
    // Writing, what it writes stands apart, where its answer will, and no step is said.
    const writing = blocksOf(source([...thread, items.says('Found it.')], true), new Map(), at)[1]
    expect(writing).toMatchObject({ doing: null })
    expect(counts(writing)).toEqual({ work: ['message', 'tool'], said: ['message'] })
    // Thinking, the line says so, by the thought's latest heading where it has one; the thought itself stays in the work.
    const thinking = blocksOf(source([items.thinks('Hm')], true), new Map(), at)[0]
    expect(thinking).toMatchObject({ doing: { tool: null, text: 'Thinking' }, work: [{ kind: 'thought', live: true }] })
    const headed = blocksOf(source([items.thinks('**Reading the call**\n\nIt retries.')], true), new Map(), at)[0]
    expect(headed).toMatchObject({ doing: { tool: null, text: 'Reading the call' } })
    // A plan, or Althar's note, isn't a step: before any, it is thinking.
    const planning = blocksOf(source([items.plan([{ content: 'Test', status: 'pending' }])], true), new Map(), at)[0]
    expect(planning).toMatchObject({ doing: { tool: null, text: 'Thinking' } })
    const noted = blocksOf(source([items.notice({ title: 'Hm' })], true), new Map(), at)[0]
    expect(noted).toMatchObject({ doing: { tool: null, text: 'Thinking' } })
  })

  it('has a running turn’s work over once what it writes after it is its answer: as Codex says, else once it is more than a note', () => {
    const work = [items.you('What runs?'), items.says('I’ll check the board.'), items.tool({ status: 'completed' })]
    const writing = (message: ThreadItem) =>
      blocksOf(source([...work, later(message, 20)], true), new Map(), at, '2026-09-29T12:01:00.000Z')[1]
    const marked = (text: string, answer: boolean): ThreadItem => {
      const said = items.says(text)
      return said.kind === 'agent_message' ? { ...said, content: { ...said.content, answer } } : said
    }
    // Codex says so: its answer from its first word, its work as long as it took until then.
    expect(writing(marked('Two', true))).toMatchObject({ live: true, answering: true, took: '20s', doing: null })
    // A word on the way, however long, is not: its work goes on.
    expect(writing(marked('Now the tasks. '.repeat(30), false))).toMatchObject({ answering: false, took: '1m 0s' })
    // Where the agent doesn't say: a sentence or two is a word on the way; more, or a list, a table or code, is its answer.
    expect(writing(items.says('Now the second task.'))).toMatchObject({ answering: false })
    expect(writing(items.says('Two tasks run:\n\n- Checkout\n- Search'))).toMatchObject({ answering: true })
    expect(writing(items.says('| Task | State |'))).toMatchObject({ answering: true })
    expect(writing(items.says('word '.repeat(70)))).toMatchObject({ answering: true })
    // Before any work, nor over, there is no work to fold.
    expect(blocksOf(source([items.you('Hi'), marked('Hello.', true)], true), new Map(), at)[1]).toMatchObject({ answering: false })
    expect(blocksOf(source([...work, marked('Two', true)]), new Map(), at)[1]).toMatchObject({ live: false, answering: false })
  })

  it("folds all of a turn a step's result ends, and stands the result under it; a task's card is a block of its own", () => {
    const result = later(items.step({ step: 'implement', summary: 'Added the retry.' }), 90)
    const thread = [items.tool(), items.says('Done.'), result, items.card(card())]
    const blocks = blocksOf(source(thread), new Map(), at)
    expect(blocks.map((block) => block.kind)).toEqual(['turn', 'step', 'card'])
    expect(blocks[0]).toMatchObject({ took: '1m 30s' })
    expect(counts(blocks[0])).toEqual({ work: ['tool', 'message'], said: [] })
    expect(blocks[1]).toMatchObject({ result: { step: 'implement', summary: 'Added the retry.' } })
    expect(blocks[2]).toMatchObject({ card: { slug: 'add-a-retry' } })
  })

  it('folds what the agent says after its step reported with the work that led to it, once it has said it', () => {
    const thread = [items.tool(), items.step({ summary: 'Added the retry.' }), later(items.says('A review starts now.'), 12)]
    const blocks = blocksOf(source(thread), new Map(), at)
    expect(blocks.map((block) => block.kind)).toEqual(['turn', 'step'])
    expect(counts(blocks[0])).toEqual({ work: ['tool', 'message'], said: [] })
    expect(blocks[0]).toMatchObject({ took: '12s' })
    // While it is still saying it, it stays where it is.
    expect(blocksOf(source(thread, true), new Map(), at).map((block) => block.kind)).toEqual(['turn', 'step', 'turn'])
  })

  it("keeps a run the lead starts on its own after its step's result as a turn of its own, with its last message in the open", () => {
    const thread = [
      items.tool(),
      items.step({ summary: 'Published.' }),
      later(items.tool(), 60),
      later(items.says('The log was under the build output.'), 70),
      later(items.says('Branch coverage clears 90%.'), 80),
    ]
    const blocks = blocksOf(source(thread), new Map(), at)
    expect(blocks.map((block) => block.kind)).toEqual(['turn', 'step', 'turn'])
    expect(counts(blocks[2])).toEqual({ work: ['tool', 'message'], said: ['message'] })
    expect(blocks[2]).toMatchObject({ said: [{ text: 'Branch coverage clears 90%.' }] })
  })
})

describe('thinking, as it goes and once it is done', () => {
  const after = (item: ThreadItem, seconds: number): ThreadItem => ({
    ...item,
    createdAt: new Date(Date.parse(NOW) + seconds * 1000).toISOString(),
  })
  const parts = (block: Block | undefined) => (block?.kind === 'turn' ? block.parts : [])

  it('says how long each thought took, until what came next, and nothing for one under a second or the last of a turn', () => {
    const thread = [
      after(items.thinks('Where is the call?'), 0),
      after(items.tool({}), 14),
      after(items.thinks('Quick.'), 15),
      after(items.says('Found it.'), 15.5),
      after(items.thinks('Trailing.'), 20),
    ]
    const [turn] = blocksOf(source(thread), new Map(), at)
    expect(parts(turn).flatMap((part) => (part.kind === 'thought' ? [part.took] : []))).toEqual(['14s', null, null])
    expect(parts(turn).some((part) => 'live' in part && part.live === true)).toBe(false)
  })

  it('times a turn’s last thought until the turn ended, where it ended thinking, as one stopped', () => {
    const thread = [after(items.you('Go'), 0), after(items.says('On it.'), 1), after(items.thinks('Where is the call?'), 2)]
    const turnOf = (ended: string | null) =>
      blocksOf({ ...source(thread), turnEnded: ended }, new Map(), at).find((block) => block.kind === 'turn')
    const ended = after(items.says(''), 14).createdAt
    expect(parts(turnOf(ended)).at(-1)).toMatchObject({ kind: 'thought', took: '12s' })
    expect(turnOf(ended)).toMatchObject({ took: '13s' })
    // The person stopped it: the line that says so comes after it, and its thought still ran until then.
    const stopped = [...thread, after(items.notice({ source: 'runtime', role: 'interrupted', title: 'Interrupted by you.' }, null), 14)]
    const interrupted = blocksOf({ ...source(stopped), turnEnded: ended }, new Map(), at)
    expect(interrupted.map((block) => block.kind)).toContain('interrupted')
    expect(parts(interrupted.find((block) => block.kind === 'turn')).at(-1)).toMatchObject({ kind: 'thought', took: '12s' })
    // Not known, it says only that it thought.
    expect(parts(turnOf(null)).at(-1)).toMatchObject({ took: null })
    // Asked again since, the end said is a later turn's.
    const askedAgain = [...thread, after(items.you('And?'), 5)]
    const [turn] = blocksOf({ ...source(askedAgain), turnEnded: ended }, new Map(), at).filter((block) => block.kind === 'turn')
    expect(parts(turn).at(-1)).toMatchObject({ took: null })
  })

  it('marks what a running turn is writing now live, thought or message, and nothing before it', () => {
    const thinking = [after(items.says('On it.'), 0), after(items.thinks('Where is'), 3)]
    const [turn] = blocksOf(source(thinking, true), new Map(), at, after(items.says(''), 9).createdAt)
    expect(parts(turn).map((part) => [part.kind, 'live' in part ? part.live : undefined])).toEqual([
      ['message', undefined],
      ['thought', true],
    ])
    // Still thinking, how long isn't said yet.
    expect(parts(turn).at(-1)).toMatchObject({ took: null })
    const writing = [after(items.thinks('Where is the call?'), 0), after(items.says('Found'), 6)]
    const [answering] = blocksOf(source(writing, true), new Map(), at)
    expect(parts(answering).map((part) => [part.kind, 'live' in part ? part.live : undefined])).toEqual([
      ['thought', undefined],
      ['message', true],
    ])
    expect(parts(answering)[0]).toMatchObject({ took: '6s' })
  })

  it('shows a message the store hasn’t placed yet live, from its first words', () => {
    const streaming = new Map<string, Streamed>([
      ['m9', { kind: 'agent_thought', agentId: 'claude-code', text: 'Hm', sequence: 1, at: NOW }],
    ])
    const [turn] = blocksOf(source([items.you('Go')], true), streaming, at).filter((block) => block.kind === 'turn')
    expect(parts(turn)).toMatchObject([{ kind: 'thought', id: 'm9', text: 'Hm', live: true }])
  })
})

describe('tool calls', () => {
  it("maps ACP's kinds to the kit's, and anything else to Other", () => {
    expect(['read', 'edit', 'delete', 'move', 'search', 'execute', 'think', 'fetch', 'switch_mode'].map(toolKindOf)).toEqual([
      ToolKind.Read,
      ToolKind.Edit,
      ToolKind.Delete,
      ToolKind.Move,
      ToolKind.Search,
      ToolKind.Run,
      ToolKind.Think,
      ToolKind.Fetch,
      ToolKind.Other,
    ])
    expect(Object.values(ToolKind).every((kind) => verbs[kind].plain !== '' && verbs[kind].running !== '' && verbs[kind].done !== '')).toBe(
      true,
    )
  })

  it('says what it does as it stands: running, done, or the plain verb when declined, failed or stopped, but a failed command ran', () => {
    expect(toolStateOf('completed', false)).toBe(ToolState.Done)
    expect(toolStateOf('failed', true)).toBe(ToolState.Failed)
    expect(toolStateOf('in_progress', true)).toBe(ToolState.Running)
    expect(toolStateOf('pending', false)).toBe(ToolState.Cancelled)
    expect(toolStateOf('failed', false, true)).toBe(ToolState.Declined)
    expect(planStateOf('pending', true)).toBe(PlanState.Queued)
    expect(
      [ToolState.Running, ToolState.Done, ToolState.Declined, ToolState.Failed, ToolState.Cancelled].map((state) =>
        verbFor(ToolKind.Run, state),
      ),
    ).toEqual(['Running', 'Ran', 'Run', 'Ran', 'Run'])
    expect(verbFor(ToolKind.Edit, ToolState.Failed)).toBe('Edit')
  })

  it('says on a refused call who refused it and why, and nothing where the person did', () => {
    expect(declinedWords('rules', '`git pull` changes the repository; this role only reads.')).toBe(
      'Althar’s rules: git pull changes the repository; this role only reads',
    )
    expect(declinedWords('coordinator', 'Outside the task.')).toBe('The coordinator: Outside the task')
    expect(declinedWords('rules')).toBe('Althar’s rules')
    expect(declinedWords('person', 'Not today')).toBeUndefined()
    const refused = items.tool({ toolKind: 'execute', declined: true, command: 'git pull', declinedBy: 'rules', declinedWhy: 'No writes.' })
    const [turn] = blocksOf(source([refused]), new Map(), at)
    const tool = turn?.kind === 'turn' ? turn.parts.find((part) => part.kind === 'tool') : undefined
    expect(tool).toMatchObject({ state: ToolState.Declined, why: 'Althar’s rules: No writes' })
  })

  it('keeps a call the person\u2019s own rule refused as the rule\u2019s words, for Althar\u2019s line under it', () => {
    const refused = items.tool({
      toolKind: 'execute',
      declined: true,
      command: 'rm -rf ~/Library',
      declinedBy: 'rules',
      declinedWhy: 'Refused by your rule `rm -rf ~/Library`.',
    })
    const [turn] = blocksOf(source([refused]), new Map(), at)
    const tool = turn?.kind === 'turn' ? turn.parts.find((part) => part.kind === 'tool') : undefined
    expect(tool).toMatchObject({ state: ToolState.Declined, refused: 'Refused by your rule `rm -rf ~/Library`.' })
    expect(tool).not.toHaveProperty('why')
  })

  it('keeps which server was down under a call to it that failed, and nothing under one that went through', () => {
    const partOf = (status: string) => {
      const call = items.tool({
        title: 'mcp__linear__save_issue',
        toolKind: 'other',
        status,
        server: { name: 'linear', down: 'needs-auth', agentId: 'claude-code' },
      })
      const [turn] = blocksOf(source([call]), new Map(), at)
      return turn?.kind === 'turn' ? turn.parts.find((part) => part.kind === 'tool') : undefined
    }
    expect(partOf('failed')).toMatchObject({ server: { name: 'linear', down: 'needs-auth', agentId: 'claude-code' } })
    expect(partOf('completed')).not.toHaveProperty('server')
  })

  it('makes a skill loaded a row naming it, and a read of its file a row saying so', () => {
    const partOf = (content: Parameters<typeof items.tool>[0]) => {
      const blocks = blocksOf({ items: [items.tool(content)], turnRunning: false, worktree: '/w' }, new Map(), at)
      const turn = blocks[0]
      return turn?.kind === 'turn' ? turn.parts[0] : undefined
    }
    expect(partOf({ title: 'Load skill: mine', toolKind: 'other', skill: { names: ['mine'], reported: true } })).toMatchObject({
      toolKind: ToolKind.Skill,
      verb: 'Loaded skill',
      target: 'mine',
    })
    expect(
      partOf({
        title: "Read file '/h/mine/SKILL.md'",
        toolKind: 'read',
        locations: [{ path: '/h/mine/SKILL.md' }],
        skill: { names: ['mine'], reported: false },
      }),
    ).toMatchObject({ toolKind: ToolKind.Skill, verb: 'Read skill', target: 'mine' })
    // A command that printed one is still what it ran.
    expect(
      partOf({
        title: 'cat',
        toolKind: 'execute',
        command: 'cat /h/mine/SKILL.md && git status',
        skill: { names: ['mine'], reported: false },
      }),
    ).toMatchObject({ toolKind: ToolKind.Run, verb: 'Ran', target: 'cat /h/mine/SKILL.md && git status', skills: { names: ['mine'] } })
  })

  it('says what it acted on: the file, the command, or its title', () => {
    const tool = (content: Parameters<typeof items.tool>[0]) => {
      const made = items.tool(content)
      if (made.kind !== 'tool_call') throw new Error('Expected a tool call')
      return made.content
    }
    expect(targetOf(tool({ locations: [{ path: '/w/a.ts' }] }), '/w')).toBe('a.ts')
    expect(targetOf(tool({ locations: [{ path: '/elsewhere/a.ts' }] }), '/w')).toBe('/elsewhere/a.ts')
    expect(targetOf(tool({ locations: [{ path: '/w/a.ts' }] }), null)).toBe('/w/a.ts')
    expect(targetOf(tool({ command: 'bun test' }), '/w')).toBe('bun test')
    expect(targetOf(tool({ title: 'Write hello.txt', toolKind: 'edit' }), '/w')).toBe('hello.txt')
    expect(targetOf(tool({ title: 'mcp__linear__search', toolKind: 'other' }), '/w')).toBe('Search')
    expect(targetOf(tool({ title: 'format sql', toolKind: 'other' }), '/w')).toBe('format sql')
    expect(targetOf(tool({ title: 'Use format_sql', toolKind: 'other' }), '/w')).toBe('format_sql')
    // A command's title is the command: none of it is a verb to take off.
    expect(targetOf(tool({ title: 'grep -n "touch" src/hall.css', toolKind: 'execute' }), '/w')).toBe('grep -n "touch" src/hall.css')
    // Codex's titles start with a verb of their own, which the row's verb says already.
    expect(targetOf(tool({ title: 'Run command', toolKind: 'execute' }), '/w')).toBe('command')
    expect(targetOf(tool({ title: 'Read file', toolKind: 'read' }), '/w')).toBe('file')
    expect(targetOf(tool({ title: 'List files', toolKind: 'search' }), '/w')).toBe('files')
  })

  it('carries the rule that let a call through without asking, and nothing where none did', () => {
    const [turn] = blocksOf(
      source([
        items.tool({ command: 'git status --short', toolKind: 'execute', allowedBy: { pattern: 'git status', match: 'prefix' } }),
        items.tool({ command: 'ls', toolKind: 'execute' }),
      ]),
      new Map(),
      at,
    )
    const tools = turn?.kind === 'turn' ? turn.parts.flatMap((part) => (part.kind === 'tool' ? [part.allowedBy ?? null] : [])) : []
    expect(tools).toEqual([{ pattern: 'git status', match: 'prefix' }, null])
  })
})

describe('repeated host news in a thread', () => {
  const kinds = (blocks: ReadonlyArray<Block>) =>
    blocks.map((block) => (block.kind === 'arrival' ? `${block.arrival.kind}×${block.count}` : block.kind))
  const passed = (id: string, where = 'PR #766') => ({
    ...items.arrival({ kind: 'checks', from: null, text: null, passed: 3, failed: 0, where }),
    id,
  })
  const failed = (id: string) => ({
    ...items.arrival({ kind: 'checks', from: null, text: null, passed: 1, failed: 2, where: 'PR #766' }),
    id,
  })
  const build = (thread: ReadonlyArray<ThreadItem>) => blocksOf(source(thread), new Map(), (iso) => iso)

  it('folds back-to-back lines of the same outcome on the same PR into the latest, counted', () => {
    const blocks = build([passed('a1'), passed('a2')])
    expect(kinds(blocks)).toEqual(['checks×2'])
    expect(blocks[0]).toMatchObject({ id: 'a1' })
  })

  it('keeps a lone line uncounted, and other PRs, other outcomes and lines split by something else apart', () => {
    expect(kinds(build([passed('a1')]))).toEqual(['checks×1'])
    expect(kinds(build([passed('a1'), passed('a2', 'PR #767')]))).toEqual(['checks×1', 'checks×1'])
    expect(kinds(build([passed('a1'), failed('a2'), passed('a3')]))).toEqual(['checks×1', 'checks×1', 'checks×1'])
    expect(kinds(build([passed('a1'), items.you('Hi'), passed('a2')]))).toEqual(['checks×1', 'you', 'checks×1'])
  })

  it('keeps same-numbered PRs in different repositories apart', () => {
    const at = (id: string, url: string) => ({
      ...items.arrival({ kind: 'checks', from: null, text: null, passed: 3, failed: 0, url }),
      id,
    })
    expect(kinds(build([at('a1', 'https://github.com/o/x/pull/12'), at('a2', 'https://github.com/o/y/pull/12')]))).toEqual([
      'checks×1',
      'checks×1',
    ])
  })

  it('folds failures only when they show the same details', () => {
    const bad = (id: string, failing: string[]) => ({
      ...items.arrival({ kind: 'checks', from: null, text: null, passed: 1, failed: 1, failing }),
      id,
    })
    expect(kinds(build([bad('a1', ['lint']), bad('a2', ['test'])]))).toEqual(['checks×1', 'checks×1'])
    expect(kinds(build([bad('a1', ['lint']), bad('a2', ['lint'])]))).toEqual(['checks×2'])
  })

  it('never folds what people said', () => {
    expect(kinds(build([items.arrival({ text: 'a' }), items.arrival({ text: 'a' })]))).toEqual(['comment×1', 'comment×1'])
  })
})

describe('merges on their way, pinned on the composer’s edge', () => {
  const PULL = 'https://github.com/kestrel/api/pull/'
  const moving = (state: 'checks' | 'merged' = 'checks') =>
    items.mergeLine({ rows: [{ number: 1224, title: 'Plan card offers Runs on', url: `${PULL}1224`, state }] })
  const kept = (id: string, label: string, url: string | null, quiet = true) =>
    items.notice(
      {
        title: `Kept your errand: merge ${label}`,
        source: 'runtime',
        errand: { id, quiet, merges: [{ label, url, task: url === null ? `task_${id}` : null, once: 'once its checks pass' }] },
      },
      null,
    )
  const tool = (title: string) => items.tool({ title, toolKind: 'other', status: 'completed' })

  it('folds a merge errand’s lines, so the turn that kept them reads as one, and keeps a moving card out of the thread for the pill', () => {
    const thread = [
      items.you('see everything thru to main'),
      items.says('Queuing #1224.'),
      kept('e1', '#1224', `${PULL}1224`),
      tool('keep_errand'),
      moving(),
      kept('e2', 'Keep for later', null),
    ]
    // No line across the thread, no second turn of the coordinator's with nothing but a call in it, and nothing at its foot.
    expect(blocksOf(source(thread), new Map(), at).map((block) => block.kind)).toEqual(['you', 'turn'])
    const groups = mergingIn(thread)
    expect(groups).toMatchObject([{ branch: null, done: false }])
    // The card's pull request once, and the merge kept for one with no pull request yet, by its task, waiting.
    expect(groups[0]?.rows.map((row) => [row.label, row.state, row.once])).toEqual([
      ['#1224', 'checks', undefined],
      ['Keep for later', 'waiting', 'once its checks pass'],
    ])
  })

  it('leaves the thread’s end to what was said since, and to a reply on its way', () => {
    const thread = [items.says('Queuing #1224.'), moving(), items.you('anything else?'), items.says('Nothing else.')]
    expect(blocksOf(source(thread), new Map(), at).map((block) => block.kind)).toEqual(['turn', 'you', 'turn'])
    const asking = [...thread, items.you('and now?')]
    expect(blocksOf(source(asking, true), new Map(), at).at(-1)?.kind).toBe('waiting')
    expect(mergingIn(asking).map((group) => group.done)).toEqual([false])
  })

  it('stands folded where it was asked once all are in, its pill’s line done', () => {
    const thread = [items.says('Queuing #1224.'), moving('merged'), items.says('All in.')]
    expect(blocksOf(source(thread), new Map(), at).map((block) => block.kind)).toEqual(['turn', 'merge_line', 'turn'])
    expect(mergingIn(thread)).toMatchObject([{ done: true, rows: [{ label: '#1224', state: 'merged' }] }])
  })

  it('goes by each errand’s newest line: a merge with nothing left is off the pill, and one that needs the person stays a line', () => {
    const done = items.notice(
      { title: 'Merged #1300. Errand done', source: 'runtime', errand: { id: 'e1', quiet: true, merges: [] } },
      null,
    )
    const held = items.notice(
      {
        title: 'Errand on hold: merge #1301 — its checks failed. Say go ahead to continue.',
        source: 'runtime',
        errand: { id: 'e2', quiet: false, merges: [{ label: '#1301', url: `${PULL}1301`, task: null, once: '' }] },
      },
      null,
    )
    const thread = [kept('e1', '#1300', `${PULL}1300`), done, held]
    expect(blocksOf(source(thread), new Map(), at).map((block) => block.kind)).toEqual(['divider'])
    expect(mergingIn(thread).flatMap((group) => group.rows.map((row) => row.label))).toEqual(['#1301'])
  })

  it('tells pull requests apart by their address, and merges kept for tasks by their task, not by the name they show', () => {
    const elsewhere = 'https://github.com/kestrel/web/pull/1224'
    const keptFor = (id: string, label: string, url: string | null, task: string | null) =>
      items.notice(
        {
          title: `Kept your errand: merge ${label}`,
          source: 'runtime',
          errand: { id, quiet: true, merges: [{ label, url, task, once: '' }] },
        },
        null,
      )
    const thread = [
      // #1224 of one repository is in; #1224 of another is only kept.
      moving('merged'),
      keptFor('e1', '#1224', elsewhere, null),
      // Two tasks that happen to show the same name.
      keptFor('e2', 'Readiness', null, 'task_a'),
      keptFor('e3', 'Readiness', null, 'task_b'),
      // The same task's merge kept twice is one.
      keptFor('e4', 'Readiness', null, 'task_b'),
    ]
    const groups = mergingIn(thread)
    // The card all in is what happened: what waits goes in a line of its own, not onto it.
    expect(groups.map((group) => [group.key, group.done])).toEqual([
      [expect.any(String), true],
      ['kept', false],
    ])
    expect(groups[1]?.rows.map((row) => [row.label, row.url])).toEqual([
      ['#1224', elsewhere],
      ['Readiness', null],
      ['Readiness', null],
    ])
  })

  it('has nothing on its way for a card left with nothing on it, as once its last one was called off', () => {
    expect(mergingIn([items.says('Queuing #1224.'), items.mergeLine({ rows: [] })])).toEqual([])
  })

  it('leaves a line of Althar’s own that isn’t a merge errand’s as it was', () => {
    const blocks = blocksOf(source([items.notice({ title: 'Switched to Codex', source: 'runtime' }, null)]), new Map(), at)
    expect(blocks.map((block) => block.kind)).toEqual(['divider'])
  })

  it('says a notice in the language in use when it names its sentence, and keeps an agent’s words as written', () => {
    const branch = items.notice({ source: 'runtime', title: 'The task ends on its branch.', copy: { key: 'endsOnBranch' } }, null)
    const host = items.notice(
      {
        source: 'runtime',
        title: 'stored title',
        description: 'stored description',
        copy: { key: 'endsOnBranchHost', with: { host: 'GitHub' } },
      },
      null,
    )
    const agent = items.notice({ title: 'Look at the diff.' })
    const old = items.notice({ source: 'runtime', title: 'Switched to Codex' }, null)
    setLocale('pseudo')
    const blocks = blocksOf(source([branch, host, agent, old]), new Map(), at)
    const text = blocks.flatMap((block) => {
      if (block.kind === 'divider') return [block.text]
      if (block.kind !== 'turn') return []
      return block.parts.flatMap((part) => (part.kind === 'notice' ? [part.text] : []))
    })
    expect(text).toEqual([
      '⟦Thé tásk énds ón íts bránch.⟧',
      "⟦Thé tásk énds ón íts bránch: GítHúb ísn't cónnéctéd.⟧ ⟦Cónnéct GítHúb fróm thé prójéct, thén ópén thé púll réqúést.⟧",
      'Look at the diff.',
      'Switched to Codex',
    ])
  })
})

describe('the MCP servers a lead started without on its worker', () => {
  const line = (servers: ReadonlyArray<Record<string, string>>) => ({
    title: 'stored title',
    description: 'stored description',
    copy: { key: 'mcpLeftOut', with: { worker: 'hermes-box', servers: JSON.stringify(servers) } },
  })

  it('names one, or says how many, each with why, in the language in use', () => {
    expect(noticeWords(line([{ name: 'playwright', why: 'update' }]))).toEqual({
      title: 'playwright isn’t on hermes-box.',
      description: 'Update hermes-box to give its leads playwright.',
    })
    expect(
      noticeWords(
        line([
          { name: 'playwright', why: 'missing', program: 'docker' },
          { name: 'site-browser', why: 'checking', program: 'uvx' },
          { name: 'linear', why: 'unreachable' },
        ]),
      ),
    ).toEqual({
      title: '3 of its MCP servers aren’t on hermes-box.',
      description:
        'playwright starts docker, which isn’t installed on hermes-box. hermes-box is still getting uvx ready for site-browser. ' +
        'linear can’t be reached from hermes-box.',
    })
    setLocale('pseudo')
    expect(noticeWords(line([{ name: 'playwright', why: 'update' }])).title).toBe('⟦pláywríght ísn’t ón hérmés-bóx.⟧')
  })

  it('says the stored English where it can’t read them: a why from a newer workspace, or none', () => {
    const stored = { title: 'stored title', description: 'stored description' }
    expect(noticeWords(line([{ name: 'playwright', why: 'somethingNew' }]))).toEqual(stored)
    expect(noticeWords(line([{ name: 'playwright', why: 'missing' }]))).toEqual(stored)
    expect(noticeWords(line([]))).toEqual(stored)
    expect(noticeWords({ ...line([]), copy: { key: 'mcpLeftOut', with: { worker: 'hermes-box', servers: 'not json' } } })).toEqual(stored)
  })
})

afterEach(() => setLocale('en'))
