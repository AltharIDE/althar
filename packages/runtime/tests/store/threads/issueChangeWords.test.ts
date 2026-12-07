import type { IssueChange } from '@althar/connectors'
import type { IssueChangesCard } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'

import { proposedWords } from '../../../src/workflow/tasks/issueChanges'
import { changeLinesWords, changeWords, lineWords, linesOf } from '../../../src/store/threads/issueChangeWords'

/*
 * Changes to issues in words (store/threads/issueChangeWords.ts): what an agent hears of
 * a card, and what a thread's transcript says of it, each field set or
 * taken off.
 */

const choice = (name: string) => ({ id: name.toLowerCase(), name })

describe('a change to an issue in words', () => {
  it('says each field, and what taking it off says', () => {
    assert.strictEqual(lineWords({ field: 'status', to: 'Done' }), 'status to Done')
    assert.strictEqual(lineWords({ field: 'priority', to: 'High' }), 'priority to High')
    assert.strictEqual(lineWords({ field: 'close', to: null }), 'closed')
    assert.strictEqual(lineWords({ field: 'assignee', to: null }), 'unassigned')
    assert.strictEqual(lineWords({ field: 'assignee', to: 'Dana' }), 'assigned to Dana')
    assert.strictEqual(lineWords({ field: 'project', to: null }), 'out of its project')
    assert.strictEqual(lineWords({ field: 'project', to: 'Checkout' }), 'project to Checkout')
    assert.strictEqual(lineWords({ field: 'milestone', to: null }), 'out of its milestone')
    assert.strictEqual(lineWords({ field: 'cycle', to: 'Cycle 4' }), 'cycle to Cycle 4')
    assert.strictEqual(lineWords({ field: 'parent', to: null }), 'out of its parent')
    assert.strictEqual(lineWords({ field: 'parent', to: 'MER-1' }), 'part of MER-1')
    assert.strictEqual(lineWords({ field: 'estimate', to: null }), 'no estimate')
    assert.strictEqual(lineWords({ field: 'estimate', to: '3' }), 'estimate to 3')
    assert.strictEqual(lineWords({ field: 'due', to: null }), 'no due date')
    assert.strictEqual(lineWords({ field: 'due', to: '2026-11-30' }), 'due 2026-11-30')
    assert.strictEqual(lineWords({ field: 'description', to: 'Body' }), 'its description rewritten')
    assert.strictEqual(lineWords({ field: 'comment', to: 'A comment' }), 'a comment')
    assert.strictEqual(lineWords({ field: 'link', to: null }), 'a link to ')
    assert.strictEqual(lineWords({ field: 'link', to: 'https://example.test/1' }), 'a link to https://example.test/1')
    assert.strictEqual(lineWords({ field: 'title', to: 'A new title' }), 'title to A new title')
    assert.strictEqual(lineWords({ field: 'labels', add: ['bug'], remove: ['docs'] }), 'labels +bug −docs')
    assert.strictEqual(lineWords({ field: 'labels', add: [], remove: [] }), 'labels ')
    assert.strictEqual(lineWords({ field: 'assignees', add: ['Dana'], remove: ['Sam'] }), 'assignees +Dana −Sam')
  })

  it('reads a card’s kept lines, and says nothing for lines it can’t read', () => {
    assert.strictEqual(changeLinesWords([]), '')
    assert.strictEqual(changeLinesWords(null), '')
    assert.strictEqual(changeLinesWords('status to Done'), '')
    assert.strictEqual(changeLinesWords([{ field: 'not a field', to: null }]), '')
    assert.strictEqual(
      changeLinesWords([
        { field: 'status', to: 'Done' },
        { field: 'close', to: null },
      ]),
      'status to Done, closed',
    )
  })

  it('turns a whole change into its lines, saying only what it changes and how people are put on', () => {
    const all: IssueChange = {
      status: choice('Done'),
      close: true,
      priority: 'high',
      assignee: { add: [choice('Dana')], remove: [choice('Sam')] },
      labels: { add: [choice('bug')], remove: [choice('docs')] },
      project: choice('Checkout'),
      milestone: null,
      cycle: choice('Cycle 4'),
      parent: null,
      estimate: 3,
      type: choice('Bug'),
      components: [choice('api'), choice('web')],
      due: '2026-11-30',
      title: 'A new title',
      description: 'A new body',
    }
    assert.deepStrictEqual(linesOf({ change: all, comment: 'Looks right.', link: { url: 'https://example.test/1', title: 'PR' } }), [
      { field: 'status', to: 'Done' },
      { field: 'close', to: null },
      { field: 'priority', to: 'High' },
      { field: 'assignees', add: ['Dana'], remove: ['Sam'] },
      { field: 'labels', add: ['bug'], remove: ['docs'] },
      { field: 'project', to: 'Checkout' },
      { field: 'milestone', to: null },
      { field: 'cycle', to: 'Cycle 4' },
      { field: 'parent', to: null },
      { field: 'estimate', to: '3' },
      { field: 'type', to: 'Bug' },
      { field: 'components', to: 'api, web' },
      { field: 'due', to: '2026-11-30' },
      { field: 'title', to: 'A new title' },
      { field: 'description', to: 'A new body' },
      { field: 'comment', to: 'Looks right.' },
      { field: 'link', to: 'https://example.test/1' },
    ])
    assert.deepStrictEqual(linesOf({ change: {} }), [])
    assert.deepStrictEqual(linesOf({ change: { assignee: null } }), [{ field: 'assignee', to: null }])
    assert.deepStrictEqual(linesOf({ change: { estimate: null, due: null } }), [
      { field: 'estimate', to: null },
      { field: 'due', to: null },
    ])
  })

  it('puts one person on a tracker that has one assignee, and says it is unassigned when none is left', () => {
    assert.deepStrictEqual(linesOf({ change: { assignee: { add: [choice('Dana'), choice('Sam')], remove: [] } }, assignees: 'one' }), [
      { field: 'assignee', to: 'Sam' },
    ])
    assert.deepStrictEqual(linesOf({ change: { assignee: { add: [], remove: [] } }, assignees: 'one' }), [{ field: 'assignee', to: null }])
    assert.deepStrictEqual(linesOf({ change: { assignee: { add: [choice('Dana')], remove: [] } } }), [
      { field: 'assignees', add: ['Dana'], remove: [] },
    ])
  })

  it('writes each issue’s change as its card says it', () => {
    assert.strictEqual(
      changeWords([
        { key: 'DEV-67', change: { status: choice('Done') } },
        { key: 'DEV-142', change: { priority: 'low' } },
      ]),
      'DEV-67: status to Done; DEV-142: priority to Low',
    )
  })
})

const card = (over: Partial<IssueChangesCard> = {}): IssueChangesCard => ({
  changesId: 'changes_1',
  note: null,
  state: 'pending',
  error: null,
  direct: false,
  issues: [
    {
      product: 'linear',
      tracker: 'Linear',
      key: 'MER-3',
      url: 'https://linear.app/meridian/issue/MER-3',
      title: 'Checkout recovery',
      changes: [{ field: 'status', to: 'Done' }],
      applied: null,
      error: null,
    },
  ],
  ...over,
})

describe('what an agent hears of the card it proposed', () => {
  it('says nothing changed where there was no card, and what was left off or already so', () => {
    assert.strictEqual(proposedWords({ card: null, left: [], already: [] }), 'Nothing changed.')
    assert.strictEqual(
      proposedWords({ card: null, left: ['MER-3: no status called Shipped.'], already: ['MER-4: status Done.'] }),
      'Nothing changed. MER-3: no status called Shipped. Already so: MER-4: status Done..',
    )
  })

  it('says a card waits on the person, with what was left off and already so after it', () => {
    const words = proposedWords({ card: card(), left: ['MER-3: no status called Shipped.'], already: ['MER-4: status Done.'] })
    assert.include(words, 'Proposed MER-3: status to Done.')
    assert.include(words, 'Nothing changes until the person applies it from its card in this thread, or discards it')
    assert.include(words, 'Not changed: MER-3: no status called Shipped.')
    assert.include(words, 'Already so: MER-4: status Done..')
  })

  it('says a direct card is done, or which of its issues did not apply and why', () => {
    assert.strictEqual(
      proposedWords({ card: card({ direct: true, state: 'applied' }), left: [], already: [] }),
      'Done: MER-3: status to Done. The thread shows it as a line.',
    )
    const failed = card({
      direct: true,
      state: 'failed',
      issues: [
        { ...card().issues[0]!, error: 'Linear asks Althar to wait before trying again.' },
        {
          product: 'linear',
          tracker: 'Linear',
          key: 'MER-4',
          url: 'https://linear.app/meridian/issue/MER-4',
          title: 'Checkout review',
          changes: [{ field: 'priority', to: 'Low' }],
          applied: true,
          error: null,
        },
      ],
    })
    const words = proposedWords({ card: failed, left: [], already: [] })
    assert.include(words, 'Tried MER-3: status to Done; MER-4: priority to Low, and not all of it applied:')
    assert.include(words, 'MER-3: Linear asks Althar to wait before trying again.')
    assert.include(words, 'The person can apply it again from its card.')
  })
})

describe('a change as a card already said it', () => {
  it('says every field it sets', () => {
    assert.strictEqual(
      changeWords([
        {
          key: 'DEV-67',
          change: {
            status: choice('Done'),
            close: true,
            priority: 'low',
            assignee: { add: [choice('Ada')], remove: [choice('Grace')] },
            labels: { add: [choice('bug')], remove: [choice('docs')] },
            project: choice('Uploads'),
            milestone: choice('Beta'),
            cycle: choice('Cycle 4'),
            parent: { id: 'i0', ref: 'DEV-1', key: 'DEV-1' },
            estimate: 3,
            type: choice('Bug'),
            components: [choice('api'), choice('web')],
            due: '2025-11-30',
            title: 'Retry uploads',
            description: 'Back off.',
          },
          comment: 'Done in #12',
          link: { url: 'https://github.com/acme/web/pull/12', title: '#12' },
        },
        { key: 'DEV-142', change: { priority: 'none' }, assignees: 'one' },
      ]),
      'DEV-67: status to Done, closed, priority to Low, assignees +Ada −Grace, labels +bug −docs, project to Uploads, milestone to Beta, cycle to Cycle 4, part of DEV-1, estimate to 3, type to Bug, components to api, web, due 2025-11-30, title to Retry uploads, its description rewritten, a comment, a link to https://github.com/acme/web/pull/12; DEV-142: priority to No priority',
    )
  })

  it('says what it takes off, and who one assignee is', () => {
    assert.strictEqual(
      changeWords([
        {
          key: 'DEV-9',
          change: { assignee: null, project: null, milestone: null, cycle: null, parent: null, estimate: null, due: null },
        },
      ]),
      'DEV-9: unassigned, out of its project, out of its milestone, out of its cycle, out of its parent, no estimate, no due date',
    )
    assert.deepStrictEqual(linesOf({ change: { assignee: { add: [choice('Ada')], remove: [] } }, assignees: 'one' }), [
      { field: 'assignee', to: 'Ada' },
    ])
    assert.deepStrictEqual(linesOf({ change: { assignee: { add: [], remove: [choice('Ada')] } }, assignees: 'one' }), [
      { field: 'assignee', to: null },
    ])
    assert.deepStrictEqual(linesOf({ change: {} }), [])
  })

  it('reads a card’s kept lines in words, and nothing of what isn’t lines', () => {
    assert.strictEqual(
      changeLinesWords([
        { field: 'assignee', to: 'Ada' },
        { field: 'link', to: null },
      ]),
      'assigned to Ada, a link to ',
    )
    assert.strictEqual(changeLinesWords('not lines'), '')
  })
})
