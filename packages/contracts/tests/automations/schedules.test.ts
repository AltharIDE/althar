import { assert, describe, it } from '@effect/vitest'
import { Schema } from 'effect'

import { Api } from '../../src/protocol/api'
import { AutomationDefinition, AutomationSnapshot, AutomationsSnapshot } from '../../src/automations/automations'
import { ThreadItem } from '../../src/api/shared'
import {
  daysWords,
  fieldsOf,
  filtersOf,
  HeardSchedule,
  isKnownSchedule,
  onceWords,
  narrowed,
  Schedule,
  scheduleInLine,
  scheduleWords,
  timeWords,
} from '../../src/automations/schedules'
import { type EventFilter, holds, patternOf } from '../../src/automations/filters'

const weekdays = { every: 'week', days: [1, 2, 3, 4, 5], at: '09:00' } as const
/** A schedule of a kind a newer workspace has: the first of each month, at 9:00. */
const monthly = { every: 'month', on: { day: 1 }, at: '09:00' }

const definitionOn = (schedule: unknown) => ({
  name: 'Morning review',
  prompt: 'Review the new pull requests.',
  schedule,
  zone: 'Europe/London',
  lead: { agentId: 'claude-code', model: 'opus' },
  work: { kind: 'review' },
  allowEverything: true,
  minutes: 45,
  late: 'once',
})
const summaryOn = (schedule: unknown) => ({
  id: 'auto1',
  projectId: 'p1',
  name: 'Morning review',
  prompt: 'Review the new pull requests.',
  schedule,
  work: 'review',
  state: 'on',
  pausedBy: null,
  pauseReason: null,
  nextAt: '2026-12-01T09:00:00.000Z',
  latest: [],
})

describe('schedules', () => {
  it('says a schedule in words', () => {
    assert.strictEqual(scheduleWords({ every: 'week', days: [1, 2, 3, 4, 5], at: '09:00' }), 'Every weekday at 9:00')
    assert.strictEqual(scheduleWords({ every: 'week', days: [7, 1, 2, 3, 4, 5, 6], at: '02:00' }), 'Every night at 2:00')
    assert.strictEqual(scheduleWords({ every: 'week', days: [1, 2, 3, 4, 5, 6, 7], at: '09:00' }), 'Every day at 9:00')
    assert.strictEqual(scheduleWords({ every: 'week', days: [5], at: '16:30' }), 'Every Friday at 16:30')
    assert.strictEqual(scheduleWords({ every: 'week', days: [6, 7], at: '10:00' }), 'Every weekend at 10:00')
    assert.strictEqual(scheduleWords({ every: 'week', days: [4, 1, 1], at: '09:00' }), 'Every Monday and Thursday at 9:00')
    assert.strictEqual(daysWords([1, 3, 5]), 'Every Monday, Wednesday and Friday')
    assert.strictEqual(scheduleWords({ every: 'hour', minute: 0 }), 'Every hour')
    assert.strictEqual(scheduleWords({ every: 'hour', minute: 5 }), 'Every hour at :05')
    assert.strictEqual(timeWords('22:30'), '22:30')
    assert.strictEqual(scheduleInLine({ every: 'week', days: [5], at: '16:00' }), 'every Friday at 16:00')
  })

  it('says one that runs once by its date, with its year where that isn’t this one', () => {
    assert.strictEqual(scheduleWords({ every: 'once', at: '2026-12-04T09:00' }), 'Once, on Friday 4 December at 9:00')
    assert.strictEqual(scheduleInLine({ every: 'once', at: '2026-12-06T22:30' }), 'once, on Sunday 6 December at 22:30')
    assert.strictEqual(onceWords('2026-12-04T09:00', 2026), 'Once, on Friday 4 December at 9:00')
    assert.strictEqual(onceWords('2026-12-04T09:00', 2026, true), 'Once, on Fri 4 Dec at 9:00')
    assert.strictEqual(onceWords('2025-01-03T09:00', 2026), 'Once, on Friday 3 January 2025 at 9:00')
  })

  it('takes one that runs once on a day the calendar has, at a time of day', () => {
    const decode = Schema.decodeUnknownExit(Schedule)
    const once = (at: unknown) => decode({ every: 'once', at })._tag === 'Success'
    assert.isTrue(once('2026-12-04T09:00') && once('2024-02-29T23:59'))
    assert.isFalse(once('2026-02-29T09:00') || once('2026-13-01T09:00') || once('2026-12-04T24:00'))
    assert.isFalse(once('2026-12-04T9:00') || once('2026-12-04') || once('09:00') || once('1999-01-01T09:00'))
    const heard = Schema.decodeUnknownSync(HeardSchedule)
    assert.deepStrictEqual(heard({ every: 'once', at: '2026-12-04T09:00' }), { every: 'once', at: '2026-12-04T09:00' })
  })

  it('takes only times of day, at least a day, and minutes past the hour', () => {
    const decode = Schema.decodeUnknownExit(Schedule)
    assert.isTrue(decode({ every: 'week', days: [1], at: '23:59' })._tag === 'Success')
    assert.isTrue(decode({ every: 'week', days: [1], at: '24:00' })._tag === 'Failure')
    assert.isTrue(decode({ every: 'week', days: [1], at: '9:00' })._tag === 'Failure')
    assert.isTrue(decode({ every: 'week', days: [], at: '09:00' })._tag === 'Failure')
    assert.isTrue(decode({ every: 'week', days: [8], at: '09:00' })._tag === 'Failure')
    assert.isTrue(decode({ every: 'hour', minute: 60 })._tag === 'Failure')
  })

  it('takes a definition with a name of a few words', () => {
    const decode = Schema.decodeUnknownExit(AutomationDefinition)
    const one = definitionOn(weekdays)
    assert.isTrue(decode(one)._tag === 'Success')
    assert.isTrue(decode({ ...one, name: '' })._tag === 'Failure')
    assert.isTrue(decode({ ...one, minutes: 1 })._tag === 'Failure')
    assert.isTrue(decode({ ...one, work: { kind: 'task', review: null, end: 'ready' } })._tag === 'Success')
  })
})

describe('an event narrowed by filters', () => {
  const fix = { field: 'title', match: 'contains', value: 'fix' } as const
  const bots = { field: 'author', match: 'isNot', value: 'dependabot' } as const

  it('says what narrows it after what happens', () => {
    assert.strictEqual(scheduleWords({ every: 'pullRequestOpened', only: [fix] }), 'When a pull request opens, if its title contains “fix”')
    assert.strictEqual(
      scheduleWords({ every: 'pullRequestOpened', only: [fix, bots] }),
      'When a pull request opens, if its title contains “fix” and its author isn’t “dependabot”',
    )
    assert.strictEqual(
      scheduleWords({ every: 'branchChecksFailed', only: [{ field: 'check', match: 'matches', value: '^e2e' }] }),
      'When the default branch’s checks fail, if a failed check matches /^e2e/',
    )
    assert.strictEqual(
      scheduleWords({ every: 'mentioned', only: [{ field: 'comment', match: 'excludes', value: 'nit' }] }),
      'When someone mentions me, if the comment doesn’t contain “nit”',
    )
    assert.strictEqual(scheduleWords({ every: 'issueLabeled', label: ' bug ' }), 'When an issue is labelled “bug”')
    assert.strictEqual(
      scheduleWords({ every: 'issueLabeled', label: 'bug', match: 'contains' }),
      'When an issue gets a label that contains “bug”',
    )
    assert.strictEqual(
      scheduleWords({ every: 'issueLabeled', label: '^p[01]$', match: 'matches', only: [fix] }),
      'When an issue gets a label that matches /^p[01]$/, if its title contains “fix”',
    )
  })

  it('takes only what the event can be narrowed by, and only a pattern that reads as one', () => {
    const takes = (schedule: unknown) => Schema.decodeUnknownExit(Schedule)(schedule)._tag === 'Success'
    assert.isTrue(takes({ every: 'pullRequestOpened', only: [fix, bots] }))
    assert.isFalse(takes({ every: 'pullRequestOpened', only: [{ ...fix, field: 'label' }] }))
    assert.isFalse(takes({ every: 'branchPushed', only: [fix] }))
    assert.isFalse(takes({ every: 'pullRequestOpened', only: [{ ...fix, value: ' ' }] }))
    assert.isTrue(takes({ every: 'pullRequestOpened', only: [{ ...fix, value: '(' }] }))
    assert.isFalse(takes({ every: 'pullRequestOpened', only: [{ ...fix, match: 'matches', value: '(' }] }))
    assert.isFalse(takes({ every: 'pullRequestOpened', only: Array.from({ length: 11 }, () => fix) }))
    assert.isTrue(takes({ every: 'issueLabeled', label: '(' }))
    assert.isFalse(takes({ every: 'issueLabeled', label: '(', match: 'matches' }))
    assert.isFalse(takes({ every: 'issueLabeled', label: 'bug', match: 'isNot' }))
  })

  it('keeps, moved to another event, the filters that one can be narrowed by', () => {
    const check = { field: 'check', match: 'is', value: 'e2e' } as const
    assert.deepStrictEqual(narrowed({ every: 'pullRequestOpened' }, [fix, check]), { every: 'pullRequestOpened', only: [fix] })
    assert.deepStrictEqual(narrowed({ every: 'checksFailed', only: [bots] }, [check]), { every: 'checksFailed', only: [check] })
    assert.deepStrictEqual(narrowed({ every: 'checksFailed', only: [bots] }, []), { every: 'checksFailed' })
    assert.deepStrictEqual(narrowed({ every: 'branchPushed' }, [fix]), { every: 'branchPushed' })
    assert.deepStrictEqual(narrowed(weekdays, [fix]), weekdays)
    assert.deepStrictEqual(filtersOf(weekdays), [])
    assert.deepStrictEqual(filtersOf({ every: 'checksFailed', only: [bots] }), [bots])
    assert.deepStrictEqual(fieldsOf('branchPushed'), [])
  })

  it('compares in any case, any of several values being so, and none for what it isn’t', () => {
    const on = (match: EventFilter['match'], value: string, values: ReadonlyArray<string>) =>
      holds({ match, value }, values, (one) => patternOf(value)?.test(one) === true)
    assert.isTrue(on('contains', 'BUG', ['docs', 'a bug']))
    assert.isFalse(on('contains', 'bug', []))
    assert.isFalse(on('excludes', 'bug', ['docs', 'a Bug']))
    assert.isTrue(on('excludes', 'bug', []))
    assert.isTrue(on('is', ' bug ', ['Bug']))
    assert.isFalse(on('is', 'bug', ['a bug']))
    assert.isFalse(on('isNot', 'bug', ['docs', 'Bug']))
    assert.isTrue(on('isNot', 'bug', ['a bug']))
    assert.isTrue(on('matches', '^p[01]$', ['docs', 'P1']))
    assert.isNull(patternOf('('))
  })

  it('reads as a newer kind where a newer workspace narrows it in a way this client doesn’t know', () => {
    const decode = Schema.decodeUnknownSync(HeardSchedule)
    assert.deepStrictEqual(decode({ every: 'pullRequestOpened', only: [fix] }), { every: 'pullRequestOpened', only: [fix] })
    assert.deepStrictEqual(decode({ every: 'pullRequestOpened', only: [{ ...fix, field: 'milestone' }] }), { every: 'unknown' })
    assert.deepStrictEqual(decode({ every: 'pullRequestOpened', only: [{ ...fix, match: 'startsWith' }] }), { every: 'unknown' })
    assert.deepStrictEqual(decode({ every: 'issueLabeled', label: 'bug', match: 'startsWith' }), { every: 'unknown' })
  })
})

describe('a schedule of a kind a newer workspace has', () => {
  it('reads as unknown, and one this client knows as itself', () => {
    const decode = Schema.decodeUnknownSync(HeardSchedule)
    assert.deepStrictEqual(decode(monthly), { every: 'unknown' })
    assert.isFalse(isKnownSchedule(decode(monthly)))
    assert.deepStrictEqual(decode(weekdays), weekdays)
    assert.isTrue(isKnownSchedule(decode({ every: 'hour', minute: 15 })))
    // Only a kind it doesn't know: one it knows, said wrong, still fails.
    assert.throws(() => decode({ every: 'week', days: [], at: '09:00' }))
    assert.throws(() => decode({ every: 7 }))
  })

  it('reads in the tab, the page and the coordinator’s card, the rest of each as said', () => {
    const tab = Schema.decodeUnknownSync(AutomationsSnapshot)({ cursor: 1, automations: [summaryOn(monthly)], allPaused: false })
    assert.deepStrictEqual(tab.automations[0]?.schedule, { every: 'unknown' })
    assert.strictEqual(tab.automations[0]?.name, 'Morning review')
    const page = Schema.decodeUnknownSync(AutomationSnapshot)({
      cursor: 1,
      automation: { ...summaryOn(monthly), definition: definitionOn(monthly), postsReviews: false, runs: [], allPaused: false },
    })
    assert.deepStrictEqual(page.automation.schedule, { every: 'unknown' })
    assert.deepStrictEqual(page.automation.definition.schedule, { every: 'unknown' })
    assert.strictEqual(page.automation.definition.minutes, 45)
    const card = Schema.decodeUnknownSync(ThreadItem)({
      id: 'i1',
      sequence: 1,
      agentId: null,
      createdAt: '2026-11-20T09:00:00.000Z',
      kind: 'automation',
      content: {
        automationId: 'auto1',
        definition: definitionOn(monthly),
        was: definitionOn(weekdays),
        ask: null,
        state: 'on',
        nextAt: null,
      },
    })
    assert.deepStrictEqual(card.kind === 'automation' && card.content.definition.schedule, { every: 'unknown' })
    assert.deepStrictEqual(card.kind === 'automation' && card.content.was?.schedule, weekdays)
  })

  it('is never sent, and a workspace takes only a kind it knows', () => {
    assert.throws(() => Schema.encodeUnknownSync(HeardSchedule)({ every: 'unknown' }))
    assert.deepStrictEqual(Schema.encodeUnknownSync(HeardSchedule)(weekdays), weekdays)
    // What a client sends to make or change one is closed: a workspace refuses a kind it doesn't know rather than guessing.
    assert.isTrue(Schema.decodeUnknownExit(Schedule)(monthly)._tag === 'Failure')
    const change = Api.requests.get('ChangeAutomation')
    assert.isDefined(change)
    const payload = Schema.decodeUnknownExit(change?.payloadSchema ?? Schema.Never)
    const commandId = `cmd_${'0'.repeat(32)}`
    assert.isTrue(payload({ commandId, automationId: 'auto1', definition: definitionOn(monthly) })._tag === 'Failure')
    assert.isTrue(payload({ commandId, automationId: 'auto1', definition: definitionOn(weekdays) })._tag === 'Success')
  })
})
