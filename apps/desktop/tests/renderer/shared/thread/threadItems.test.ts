import type { ThreadItem } from '@althar/contracts'
import { describe, expect, it } from 'vitest'

import { isFinished } from '../../../../src/renderer/shared/calls/calls'
import { mergeItems, messageMove, queuedOf, sending, unsent } from '../../../../src/renderer/shared/items/items'
import { type Block, blocksOf } from '../../../../src/renderer/shared/thread/thread'
import { items } from '../../../fixtures'

/*
 * A thread's items as the window holds them: the person's own sends and what
 * waits its turn, and a tool call as a turn draws it.
 */

const turnOf = (thread: ReadonlyArray<ThreadItem>): Extract<Block, { kind: 'turn' }> | undefined =>
  blocksOf({ items: thread, turnRunning: false, worktree: '/w/kestrel' }, new Map(), () => 'just now').find(
    (block): block is Extract<Block, { kind: 'turn' }> => block.kind === 'turn',
  )

describe('what the person sent', () => {
  it('keeps one motion identity when a stale prediction is corrected into the queue, then delivered', () => {
    const sent = sending([], { text: 'Next', queued: false, interrupting: false })
    const copy = sent.items[0]
    if (copy === undefined) throw new Error('No optimistic message')
    const stored = items.you('Next', { state: 'queued', interrupting: false })
    const queued = mergeItems(sent.items, [stored])
    expect(queued).toHaveLength(1)
    expect(queuedOf(queued, true)[0]?.move).toBe(messageMove(copy))
    const delivered = { ...stored, input: { state: 'delivered' as const, interrupting: false } }
    const final = mergeItems(queued, [delivered])
    expect(final).toHaveLength(1)
    expect(messageMove(delivered)).toBe(messageMove(copy))
  })

  it('keeps that some of a message’s words were dictated, on its copy and in the queue', () => {
    const sent = sending([items.says('Ready.')], { text: 'Use the helper', queued: true, interrupting: false, dictated: true })
    const copy = sent.items.at(-1)
    expect(copy?.kind === 'user_message' && copy.input).toEqual({ state: 'queued', interrupting: false, dictated: true })
    // The optimistic copy and the stored item both keep that the words were dictated.
    const waited = items.you('Use the helper', { state: 'queued', interrupting: false, dictated: true })
    expect(queuedOf([waited], true)).toEqual([
      { id: waited.id, move: `message:${waited.id}`, text: 'Use the helper', pictures: [], files: [], dictated: true },
    ])
    // Typed, it says nothing of it.
    const typed = items.you('Typed', { state: 'queued', interrupting: false })
    expect(queuedOf([typed], true)[0]).not.toHaveProperty('dictated')
  })

  it('leaves the thread as it is when a send that failed has no copy to take away', () => {
    const thread = [items.you('Add a retry'), items.says('On it.')]
    expect(unsent(thread, 'sending:gone', 'Something else')).toBe(thread)
  })
})

describe('a task finished, waiting in Needs you', () => {
  it('counts a plain task that is ready, and a review only once its review was answered', () => {
    expect(isFinished({ kind: 'plain', phase: 'ready' })).toBe(true)
    expect(isFinished({ kind: 'plain', phase: 'running' })).toBe(false)
    expect(isFinished({ kind: 'review', phase: 'ready', reviewing: { posted: { at: 'then' }, waiting: false } })).toBe(true)
    // Its draft still waits to be posted.
    expect(isFinished({ kind: 'review', phase: 'ready', reviewing: { posted: { at: 'then' }, waiting: true } })).toBe(false)
    expect(isFinished({ kind: 'review', phase: 'ready', reviewing: null })).toBe(false)
    expect(isFinished({ kind: 'change', phase: 'ready' })).toBe(false)
  })
})

describe('a tool call in a turn', () => {
  it('shows a command as it reads at a glance, where it was said shorter', () => {
    const long = 'cd /w/kestrel && bun install --frozen-lockfile && bun run test -- --reporter=dot'
    const turn = turnOf([items.you('Test it'), items.tool({ title: long, toolKind: 'execute', command: long, label: 'bun run test' })])
    expect(turn?.parts.find((part) => part.kind === 'tool')).toMatchObject({ command: long, label: 'bun run test' })
  })

  it('leaves out a tool call that asks the person something: its question stands in its place', () => {
    const turn = turnOf([
      items.you('Pick one'),
      items.tool({ title: 'AskUserQuestion', toolKind: 'other', asks: true }),
      items.says('I asked which database.'),
    ])
    expect(turn?.parts.map((part) => part.kind)).toEqual(['message'])
  })
})
