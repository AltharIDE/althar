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
  narrowed,
  ordinal,
  Schedule,
  scheduleInLine,
  scheduleWords,
  shortMonthsApply,
  timeWords,
} from '../../src/automations/schedules'
import { type EventFilter, holds, patternOf } from '../../src/automations/filters'

const weekdays = { every: 'week', days: [1, 2, 3, 4, 5], at: '09:00' } as const
/** A schedule of a kind a newer workspace has, and this client doesn't: the first of January each year, at 9:00. */
const yearly = { every: 'year', on: { month: 1, day: 1 }, at: '09:00' }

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

  it('says a monthly schedule in words', () => {
    assert.strictEqual(scheduleWords({ every: 'month', on: { weekday: 1, nth: 1 }, at: '09:00' }), 'Monthly, on the first Monday at 9:00')
    assert.strictEqual(
      scheduleWords({ every: 'month', on: { weekday: 2, nth: 2 }, at: '14:30' }),
      'Monthly, on the second Tuesday at 14:30',
    )
    assert.strictEqual(scheduleWords({ every: 'month', on: { weekday: 5, nth: -1 }, at: '16:00' }), 'Monthly, on the last Friday at 16:00')
    assert.strictEqual(scheduleWords({ every: 'month', on: { day: 1 }, at: '09:00' }), 'Monthly, on the 1st at 9:00')
    assert.strictEqual(scheduleWords({ every: 'month', on: { day: 22 }, at: '09:00' }), 'Monthly, on the 22nd at 9:00')
    assert.strictEqual(scheduleWords({ every: 'month', on: { day: 13 }, at: '09:00' }), 'Monthly, on the 13th at 9:00')
    assert.strictEqual(scheduleWords({ every: 'month', on: { day: -1 }, at: '09:00' }), 'Monthly, on the last day at 9:00')
    assert.strictEqual(scheduleInLine({ every: 'month', on: { day: 3 }, at: '09:00' }), 'monthly, on the 3rd at 9:00')
    assert.strictEqual([1, 2, 3, 4, 11, 12, 13, 21, 31].map(ordinal).join(), '1st,2nd,3rd,4th,11th,12th,13th,21st,31st')
  })

  it('tells which monthly days a short month cuts short', () => {
    assert.isTrue(shortMonthsApply({ every: 'month', on: { day: 29 }, at: '09:00' }))
    assert.isTrue(shortMonthsApply({ every: 'month', on: { day: 31 }, at: '09:00' }))
    assert.isFalse(shortMonthsApply({ every: 'month', on: { day: 28 }, at: '09:00' }))
    assert.isFalse(shortMonthsApply({ every: 'month', on: { day: -1 }, at: '09:00' }))
    assert.isFalse(shortMonthsApply({ every: 'month', on: { weekday: 5, nth: -1 }, at: '09:00' }))
    assert.isFalse(shortMonthsApply({ every: 'hour', minute: 0 }))
  })

  it('takes a monthly day of 1 to 31 or the last, and a weekday as the first to the fourth or the last', () => {
    const decode = Schema.decodeUnknownExit(Schedule)
    const day = (on: unknown) => decode({ every: 'month', on, at: '09:00' })._tag === 'Success'
    assert.isTrue(day({ day: 1 }) && day({ day: 31 }) && day({ day: -1 }))
    assert.isFalse(day({ day: 0 }) || day({ day: 32 }) || day({ day: -2 }) || day({ day: 1.5 }))
    assert.isTrue(day({ weekday: 1, nth: 1 }) && day({ weekday: 7, nth: -1 }) && day({ weekday: 3, nth: 4 }))
    assert.isFalse(day({ weekday: 1, nth: 5 }) || day({ weekday: 1, nth: 0 }) || day({ weekday: 8, nth: 1 }) || day({ weekday: 1 }))
    assert.isFalse(decode({ every: 'month', on: { day: 1 }, at: '9:00' })._tag === 'Success')
  })

  it('still takes the schedules kept before monthly ones', () => {
    const decode = Schema.decodeUnknownExit(Schedule)
    assert.isTrue(decode({ every: 'week', days: [1, 5], at: '09:00' })._tag === 'Success')
    assert.isTrue(decode({ every: 'hour', minute: 30 })._tag === 'Success')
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
    assert.deepStrictEqual(decode(yearly), { every: 'unknown' })
    assert.isFalse(isKnownSchedule(decode(yearly)))
    assert.deepStrictEqual(decode(weekdays), weekdays)
    assert.isTrue(isKnownSchedule(decode({ every: 'hour', minute: 15 })))
    const month = { every: 'month', on: { weekday: 2, nth: 2 }, at: '16:00' } as const
    assert.deepStrictEqual(decode(month), month)
    assert.isTrue(isKnownSchedule(decode(month)))
    // Only a kind it doesn't know: one it knows, said wrong, still fails.
    assert.throws(() => decode({ every: 'week', days: [], at: '09:00' }))
    assert.throws(() => decode({ every: 7 }))
  })

  it('reads in the tab, the page and the coordinator’s card, the rest of each as said', () => {
    const tab = Schema.decodeUnknownSync(AutomationsSnapshot)({ cursor: 1, automations: [summaryOn(yearly)], allPaused: false })
    assert.deepStrictEqual(tab.automations[0]?.schedule, { every: 'unknown' })
    assert.strictEqual(tab.automations[0]?.name, 'Morning review')
    const page = Schema.decodeUnknownSync(AutomationSnapshot)({
      cursor: 1,
      automation: { ...summaryOn(yearly), definition: definitionOn(yearly), postsReviews: false, runs: [], allPaused: false },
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
        definition: definitionOn(yearly),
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
    assert.isTrue(Schema.decodeUnknownExit(Schedule)(yearly)._tag === 'Failure')
    const change = Api.requests.get('ChangeAutomation')
    assert.isDefined(change)
    const payload = Schema.decodeUnknownExit(change?.payloadSchema ?? Schema.Never)
    const commandId = `cmd_${'0'.repeat(32)}`
    assert.isTrue(payload({ commandId, automationId: 'auto1', definition: definitionOn(yearly) })._tag === 'Failure')
    assert.isTrue(payload({ commandId, automationId: 'auto1', definition: definitionOn(weekdays) })._tag === 'Success')
  })
})
