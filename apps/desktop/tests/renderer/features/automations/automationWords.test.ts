import { describe, expect, it, vi } from 'vitest'

import type { Nth, Weekday } from '@althar/contracts'
import { AutomationRunState } from '@althar/ui/foundations'

import { usualLead } from '../../../../src/renderer/features/automations/lead'
import { blankDefinition } from '../../../../src/renderer/features/automations/useAutomations'
import {
  comesIn,
  endsFor,
  endsInPullRequest,
  endsValueOf,
  endsWords,
  FIRST_WORK,
  firstOf,
  inOrder,
  knownDefinition,
  labelledOf,
  labelOf,
  limitWords,
  markOf,
  minuteChoices,
  monthlyOf,
  monthOf,
  nextAtAfter,
  needsYou,
  nextShort,
  nextSlot,
  nextWords,
  onlyOf,
  runAt,
  runStateOf,
  runWords,
  sameSchedule,
  sameStep,
  scheduleOf,
  standingOf,
  startedBy,
  text,
  timeOf,
  triggerOf,
  weeklyOf,
  whenNoteOf,
  whenStarts,
  whenValueOf,
  whenWords,
  workOf,
  workOn,
  wrongOf,
} from '../../../../src/renderer/features/automations/words'
import { agents, automationRun, automationSummary, card, definition, items } from '../../../fixtures'

/* Every weekday at 9:00, as a new one starts. */
const FIRST = { every: 'week', days: [1, 2, 3, 4, 5], at: '09:00' } as const
const BUG = labelledOf({ match: 'is', value: 'bug' })

/** What a start offers, on a schedule. */
const choicesOf = (schedule: Parameters<typeof whenStarts>[0], start = 'time') =>
  whenStarts(schedule).find((one) => one.value === start)?.choices ?? []

/* Times on this Mac's clock: Tuesday 29 September 2026, at noon. */
const local = (day: number, hours: number, minutes = 0) => new Date(2026, 8, day, hours, minutes)
const NOON = local(29, 12)
const weekday = (at: Date, form: 'long' | 'short') => at.toLocaleDateString(undefined, { weekday: form })
const date = (at: Date) => at.toLocaleDateString(undefined, { day: 'numeric', month: 'short' })

describe('when an automation runs, in words', () => {
  it('names a preset as the When menu does, and any other schedule as the coordinator says it', () => {
    expect(whenWords({ every: 'week', days: [7, 1, 2, 3, 4, 5, 6], at: '02:00' })).toBe('Every night at 2:00')
    expect(whenWords({ every: 'week', days: [5, 1, 2, 3, 4], at: '09:00' })).toBe('Every weekday at 9:00')
    expect(whenWords({ every: 'hour', minute: 0 })).toBe('Every hour')
    expect(whenWords({ every: 'hour', minute: 15 })).toBe('Every hour at :15')
    expect(whenWords({ every: 'week', days: [2, 4], at: '22:30' })).toBe('Every Tuesday and Thursday at 22:30')
  })

  it('offers the presets, and the schedule it is on where it is none of them', () => {
    expect(choicesOf({ every: 'week', days: [1], at: '09:00' }).map((choice) => choice.value)).toEqual([
      'weekdays',
      'daily',
      'monday',
      'friday',
      'nightly',
      'hourly',
    ])
    const own = { every: 'week' as const, days: [6, 7] as const, at: '10:00' }
    expect(whenValueOf(own)).toBe('own')
    expect(choicesOf(own)[6]).toEqual({ value: 'own', label: 'Every weekend at 10:00' })
    expect(scheduleOf('own', own)).toBe(own)
    expect(scheduleOf('friday', own)).toEqual({ every: 'week', days: [5], at: '16:00' })
  })

  it('says a monthly schedule, and offers it as the schedule it is on', () => {
    const first = { every: 'month' as const, on: { weekday: 1 as const, nth: 1 as const }, at: '09:00' }
    expect(whenWords(first)).toBe('Monthly, on the first Monday at 9:00')
    expect(whenValueOf(first)).toBe('own')
    expect(choicesOf(first)[6]).toEqual({ value: 'own', label: 'Monthly, on the first Monday at 9:00' })
    expect(whenWords({ every: 'month', on: { day: -1 }, at: '17:00' })).toBe('Monthly, on the last day at 17:00')
  })

  it('tells monthly schedules apart by their day and time', () => {
    const first = { every: 'month' as const, on: { day: 1 }, at: '09:00' }
    expect(sameSchedule(first, { every: 'month', on: { day: 1 }, at: '09:00' })).toBe(true)
    expect(sameSchedule(first, { every: 'month', on: { day: 2 }, at: '09:00' })).toBe(false)
    expect(sameSchedule(first, { every: 'month', on: { day: 1 }, at: '10:00' })).toBe(false)
    expect(sameSchedule(first, { every: 'month', on: { weekday: 1, nth: 1 }, at: '09:00' })).toBe(false)
    expect(sameSchedule(first, { every: 'week', days: [1], at: '09:00' })).toBe(false)
    expect(sameSchedule({ every: 'week', days: [1], at: '09:00' }, first)).toBe(false)
    expect(sameSchedule(first, { every: 'hour', minute: 0 })).toBe(false)
  })

  it('starts Monthly from the schedule’s own day, or the first Monday at its time (9:00 for an hourly one), and makes a monthly one', () => {
    expect(monthOf({ every: 'month', on: { day: 15 }, at: '07:30' })).toEqual({ on: { day: 15 }, at: '07:30' })
    expect(monthOf({ every: 'week', days: [3], at: '07:30' })).toEqual({ on: { weekday: 1, nth: 1 }, at: '07:30' })
    expect(monthOf({ every: 'hour', minute: 0 })).toEqual({ on: { weekday: 1, nth: 1 }, at: '09:00' })
    const was = { every: 'hour' as const, minute: 0 }
    expect(monthlyOf({ on: { day: 31 }, at: '08:00' }, was)).toEqual({ every: 'month', on: { day: 31 }, at: '08:00' })
    expect(monthlyOf({ on: { day: -1 }, at: '08:00' }, was)).toEqual({ every: 'month', on: { day: -1 }, at: '08:00' })
    expect(monthlyOf({ on: { weekday: 5, nth: -1 }, at: '16:00' }, was)).toEqual({
      every: 'month',
      on: { weekday: 5, nth: -1 },
      at: '16:00',
    })
    // What no schedule says leaves it as it was.
    expect(monthlyOf({ on: { day: 32 }, at: '08:00' }, was)).toBe(was)
    expect(monthlyOf({ on: { weekday: 8, nth: 1 }, at: '08:00' }, was)).toBe(was)
    expect(monthlyOf({ on: { weekday: 1, nth: 5 }, at: '08:00' }, was)).toBe(was)
  })

  it('moves the next run with the schedule, and leaves one that has none, or the same schedule, as it is', () => {
    const weekdays = { every: 'week' as const, days: [1, 2, 3, 4, 5] as const, at: '09:00' }
    const tomorrow = local(30, 9).toISOString()
    // The last Friday of September has gone: October's, not tomorrow's.
    expect(nextAtAfter(tomorrow, weekdays, { every: 'month', on: { weekday: 5, nth: -1 }, at: '09:00' }, NOON)).toBe(
      local(60, 9).toISOString(),
    )
    expect(nextAtAfter(tomorrow, weekdays, { every: 'week', days: [1, 2, 3, 4, 5], at: '09:00' }, NOON)).toBe(tomorrow)
    expect(nextAtAfter(null, weekdays, { every: 'month', on: { day: 1 }, at: '09:00' }, NOON)).toBeNull()
  })

  it('says the short-month rule only for a day some months lack', () => {
    expect(whenNoteOf({ every: 'month', on: { day: 31 }, at: '09:00' })).toBe('A month without a 31st runs on its last day.')
    expect(whenNoteOf({ every: 'month', on: { day: 30 }, at: '09:00' })).toBe('A month without a 30th runs on its last day.')
    expect(whenNoteOf({ every: 'month', on: { day: 29 }, at: '09:00' })).toBe('A month without a 29th runs on its last day.')
    expect(whenNoteOf({ every: 'month', on: { day: 28 }, at: '09:00' })).toBeUndefined()
    expect(whenNoteOf({ every: 'month', on: { day: -1 }, at: '09:00' })).toBeUndefined()
    expect(whenNoteOf({ every: 'month', on: { weekday: 5, nth: -1 }, at: '09:00' })).toBeUndefined()
    expect(whenNoteOf({ every: 'week', days: [1], at: '09:00' })).toBeUndefined()
  })

  it('tells schedules apart by their days and time, or their minute', () => {
    expect(sameSchedule({ every: 'hour', minute: 0 }, { every: 'hour', minute: 0 })).toBe(true)
    expect(sameSchedule({ every: 'hour', minute: 0 }, { every: 'hour', minute: 5 })).toBe(false)
    expect(sameSchedule({ every: 'hour', minute: 0 }, { every: 'week', days: [1], at: '09:00' })).toBe(false)
    expect(sameSchedule({ every: 'week', days: [1], at: '09:00' }, { every: 'hour', minute: 0 })).toBe(false)
    expect(sameSchedule({ every: 'week', days: [2, 1], at: '09:00' }, { every: 'week', days: [1, 2], at: '09:00' })).toBe(true)
    expect(sameSchedule({ every: 'week', days: [1], at: '09:00' }, { every: 'week', days: [1], at: '10:00' })).toBe(false)
  })

  it('says a schedule of a kind a newer workspace has as a newer kind, and sends back no definition on it', () => {
    const unknown = { every: 'unknown' } as const
    expect(whenWords(unknown)).toBe('A newer kind of schedule')
    expect(whenValueOf(unknown)).toBe('own')
    expect(choicesOf(unknown)[6]).toEqual({ value: 'own', label: 'A newer kind of schedule' })
    // Two it doesn't know it can't tell apart; one it knows is another.
    expect(sameSchedule(unknown, unknown)).toBe(true)
    expect(sameSchedule(unknown, { every: 'hour', minute: 0 })).toBe(false)
    expect(sameSchedule({ every: 'week', days: [1], at: '09:00' }, unknown)).toBe(false)
    expect(knownDefinition({ ...definition(), schedule: unknown })).toBeNull()
    expect(knownDefinition(definition())).toEqual(definition())
  })

  it('offers what starts it first, a time or what an event happens to, each with only its own; a label asked for by the one that needs it', () => {
    expect(whenStarts(FIRST).map((start) => [start.value, start.label, start.timed ?? false])).toEqual([
      ['time', 'On a schedule', true],
      ['pullRequest', 'A pull request', false],
      ['branch', 'The default branch', false],
      ['issue', 'An issue', false],
    ])
    const values = (start: string) => choicesOf(FIRST, start).map((choice) => choice.value)
    expect(values('pullRequest')).toEqual([
      'pullRequestOpened',
      'reviewRequested',
      'pullRequestPushed',
      'checksFailed',
      'pullRequestConflicted',
      'pullRequestApproved',
      'changesRequested',
      'pullRequestCommented',
      'mentioned',
      'pullRequestMerged',
      'pullRequestClosed',
    ])
    expect(values('branch')).toEqual(['branchPushed', 'branchChecksFailed'])
    expect(values('issue')).toEqual(['issueOpened', 'issueAssigned', 'issueLabeled'])
    expect(choicesOf(FIRST, 'pullRequest')[3]).toEqual({ value: 'checksFailed', label: 'has failing checks' })
    expect(choicesOf(FIRST, 'issue').at(-1)).toEqual({ value: 'issueLabeled', label: 'gets a label', asks: 'label' })
    // Which it is on, and what each begins on once picked.
    expect(startedBy(FIRST)).toBe('time')
    expect(startedBy({ every: 'unknown' })).toBe('time')
    expect(startedBy({ every: 'mentioned' })).toBe('pullRequest')
    expect(startedBy(BUG)).toBe('issue')
    expect(['time', 'pullRequest', 'branch', 'issue'].map(firstOf)).toEqual([
      FIRST,
      { every: 'pullRequestOpened' },
      { every: 'branchPushed' },
      { every: 'issueOpened' },
    ])
    const failing = { every: 'checksFailed' } as const
    expect(whenWords(failing)).toBe('When a pull request’s checks fail')
    expect(whenValueOf(failing)).toBe('checksFailed')
    expect(scheduleOf('branchPushed', FIRST)).toEqual({ every: 'branchPushed' })
    expect(sameSchedule(failing, { every: 'checksFailed' })).toBe(true)
    expect(sameSchedule(failing, { every: 'branchChecksFailed' })).toBe(false)
    expect(sameSchedule(failing, FIRST)).toBe(false)
    expect(sameSchedule({ every: 'hour', minute: 0 }, failing)).toBe(false)
    // Another time starts from every weekday at 9:00, as from one every hour.
    expect(timeOf(failing)).toEqual({ days: [1, 2, 3, 4, 5], at: '09:00' })
  })

  it('runs on an issue labelled as it says, its label compared exactly, by a part of it, or by a pattern', () => {
    expect(labelledOf({ match: 'is', value: ' bug ' })).toEqual({ every: 'issueLabeled', label: 'bug' })
    expect(labelOf(BUG)).toEqual({ match: 'is', value: 'bug' })
    expect(labelOf(FIRST)).toBeUndefined()
    expect(whenWords(BUG)).toBe('When an issue is labelled “bug”')
    expect(whenValueOf(BUG)).toBe('issueLabeled')
    const areas = labelledOf({ match: 'matches', value: '^area/' })
    expect(areas).toEqual({ every: 'issueLabeled', label: '^area/', match: 'matches' })
    expect(labelOf(areas)).toEqual({ match: 'matches', value: '^area/' })
    expect(sameSchedule(BUG, labelledOf({ match: 'is', value: 'bug' }))).toBe(true)
    expect(sameSchedule(BUG, labelledOf({ match: 'contains', value: 'bug' }))).toBe(false)
    expect(sameSchedule(BUG, labelledOf({ match: 'is', value: 'docs' }))).toBe(false)
  })

  it('narrows an event by what it has, never a time, each change the whole schedule; what it has goes on to another event', () => {
    const change = vi.fn()
    expect(onlyOf(FIRST, change)).toBeUndefined()
    const opened = { every: 'pullRequestOpened' } as const
    const only = onlyOf(opened, change)
    expect(only?.filters).toEqual([])
    expect(only?.fields.map((field) => field.label)).toEqual(['Title', 'Author', 'Branch', 'Target branch'])
    expect(only?.matches.map((match) => match.label)).toEqual(['contains', 'doesn’t contain', 'is', 'isn’t', 'matches regex'])
    const fix = { field: 'title', match: 'matches', value: '^fix' } as const
    const bot = { field: 'author', match: 'isNot', value: 'dependabot' } as const
    only?.onChange([fix, bot, { field: 'newer', match: 'is', value: 'x' }])
    const narrow = { ...opened, only: [fix, bot] }
    expect(change).toHaveBeenLastCalledWith(narrow)
    expect(sameSchedule(narrow, opened)).toBe(false)
    expect(whenWords(narrow)).toBe('When a pull request opens, if its title matches /^fix/ and its author isn’t “dependabot”')
    onlyOf(narrow, change)?.onChange([])
    expect(change).toHaveBeenLastCalledWith(opened)
    // Another event keeps what it can be narrowed by, and drops the rest.
    expect(scheduleOf('checksFailed', narrow)).toEqual({ every: 'checksFailed', only: [fix, bot] })
    expect(scheduleOf('issueOpened', narrow)).toEqual({ every: 'issueOpened', only: [fix] })
    expect(scheduleOf('daily', narrow)).toEqual({ every: 'week', days: [1, 2, 3, 4, 5, 6, 7], at: '09:00' })
  })

  it('refuses a pattern that doesn’t read, and takes any other text as it is', () => {
    expect(wrongOf({ match: 'matches', value: 'fix(' })).toBe('This isn’t a valid regex')
    expect(wrongOf({ match: 'matches', value: '^(fix|feat)' })).toBeUndefined()
    expect(wrongOf({ match: 'contains', value: 'fix(' })).toBeUndefined()
  })

  it('marks what starts it: a time, a pull request, the default branch or an issue; and knows those that run as something happens', () => {
    expect(triggerOf(FIRST)).toBe('time')
    expect(triggerOf({ every: 'hour', minute: 0 })).toBe('time')
    expect(triggerOf({ every: 'unknown' })).toBe('time')
    expect(triggerOf({ every: 'pullRequestOpened' })).toBe('pullRequests')
    expect(triggerOf({ every: 'mentioned' })).toBe('pullRequests')
    expect(triggerOf({ every: 'branchPushed' })).toBe('branch')
    expect(triggerOf({ every: 'issueAssigned' })).toBe('issues')
    expect(triggerOf(BUG)).toBe('issues')
    expect(comesIn({ every: 'pullRequestOpened' })).toBe(true)
    expect(comesIn(BUG)).toBe(true)
    expect(comesIn(FIRST)).toBe(false)
    expect(comesIn({ every: 'unknown' })).toBe(false)
  })

  it('starts Another time from the schedule’s days and time, or every weekday at 9:00 for one every hour, and makes a weekly one', () => {
    expect(timeOf({ every: 'week', days: [3], at: '07:30' })).toEqual({ days: [3], at: '07:30' })
    expect(timeOf({ every: 'hour', minute: 0 })).toEqual({ days: [1, 2, 3, 4, 5], at: '09:00' })
    expect(weeklyOf({ days: [6, 9, 7], at: '08:00' })).toEqual({ every: 'week', days: [6, 7], at: '08:00' })
  })

  it('works out when a schedule comes next on this Mac, for a card not turned on yet', () => {
    expect(nextSlot({ every: 'week', days: [1, 2, 3, 4, 5], at: '09:00' }, NOON)).toEqual(local(30, 9))
    expect(nextSlot({ every: 'week', days: [2], at: '14:00' }, NOON)).toEqual(local(29, 14))
    expect(nextSlot({ every: 'week', days: [2], at: '09:00' }, NOON)).toEqual(local(36, 9))
    expect(nextSlot({ every: 'hour', minute: 30 }, NOON)).toEqual(local(29, 12, 30))
    expect(nextSlot({ every: 'hour', minute: 0 }, NOON)).toEqual(local(29, 13))
    // A schedule with no day it could run on stays where it is.
    expect(nextSlot({ every: 'week', days: [], at: '09:00' }, NOON)).toEqual(NOON)
  })

  it('works out when a monthly schedule comes next: a short month on its last day, the nth weekday, the last one counted from the end', () => {
    // NOON is Tuesday 29 September 2026; September has 30 days, and 1 October is a Thursday.
    const monthly = (on: { day: number } | { weekday: Weekday; nth: Nth }, at = '09:00') => ({ every: 'month' as const, on, at })
    expect(nextSlot(monthly({ day: 1 }), NOON)).toEqual(local(31, 9))
    expect(nextSlot(monthly({ day: 29 }, '14:00'), NOON)).toEqual(local(29, 14))
    expect(nextSlot(monthly({ day: 29 }), NOON)).toEqual(local(59, 9))
    // The 31st and the last day are the 30th in September.
    expect(nextSlot(monthly({ day: 31 }), NOON)).toEqual(local(30, 9))
    expect(nextSlot(monthly({ day: -1 }), NOON)).toEqual(local(30, 9))
    expect(nextSlot(monthly({ weekday: 1, nth: 1 }), NOON)).toEqual(local(35, 9))
    expect(nextSlot(monthly({ weekday: 2, nth: 2 }), NOON)).toEqual(local(43, 9))
    expect(nextSlot(monthly({ weekday: 5, nth: -1 }), NOON)).toEqual(local(60, 9))
    expect(nextSlot(monthly({ weekday: 2, nth: -1 }, '14:00'), NOON)).toEqual(local(29, 14))
    expect(nextSlot(monthly({ weekday: 2, nth: -1 }), NOON)).toEqual(local(57, 9))
    // A leap February has a 29th, and its last Friday is the 25th; across the year's end.
    const february = new Date(2028, 1, 10, 12)
    expect(nextSlot(monthly({ day: 31 }), february)).toEqual(new Date(2028, 1, 29, 9))
    expect(nextSlot(monthly({ weekday: 5, nth: -1 }), february)).toEqual(new Date(2028, 1, 25, 9))
    expect(nextSlot(monthly({ day: 15 }), new Date(2026, 11, 20, 12))).toEqual(new Date(2027, 0, 15, 9))
    // Words give it its date: "on 13 Oct at 9:00".
    expect(nextWords(local(43, 9), NOON)).toBe(`on ${date(local(43, 9))} at 9:00`)
  })

  it('says when it runs next as a sentence reads it: today, tonight, tomorrow, on a weekday, or on the date', () => {
    expect(nextWords(local(29, 14), NOON)).toBe('today at 14:00')
    expect(nextWords(local(29, 22, 5), NOON)).toBe('tonight at 22:05')
    expect(nextWords(local(30, 2), NOON)).toBe('tonight at 2:00')
    expect(nextWords(local(30, 9), NOON)).toBe('tomorrow at 9:00')
    expect(nextWords(local(32, 16), NOON)).toBe(`on ${weekday(local(32, 16), 'long')} at 16:00`)
    expect(nextWords(local(40, 9), NOON)).toBe(`on ${date(local(40, 9))} at 9:00`)
    expect(nextShort(local(30, 9).toISOString(), NOON)).toBe('Next tomorrow 9:00')
    expect(nextShort(local(32, 16).toISOString(), NOON)).toBe(`Next on ${weekday(local(32, 16), 'long')} 16:00`)
  })

  it('says when a run was: today, yesterday, a weekday this week, or the date', () => {
    expect(runAt(local(29, 9, 2).toISOString(), NOON)).toBe('Today 9:02')
    expect(runAt(local(28, 9).toISOString(), NOON)).toBe('Yesterday 9:00')
    expect(runAt(local(25, 16).toISOString(), NOON)).toBe(`${weekday(local(25, 16), 'short')} 16:00`)
    expect(runAt(local(10, 9).toISOString(), NOON)).toBe(`${date(local(10, 9))} 9:00`)
  })
})

describe('what came of a run', () => {
  it('says what it made, found, or why it was skipped, missed or failed, and its own word where it says nothing', () => {
    expect(runWords(automationRun())).toBe('Review #264')
    expect(runWords(automationRun({ subject: null }))).toBe('Review #264')
    expect(runWords(automationRun({ subject: null, task: null }))).toBe('Made something')
    // A run that went to another plan says so after what it made, and whatever its ending.
    expect(runWords(automationRun({ reason: 'OpenCode Go refused its sign-in, so its lead ran on Claude Code.' }))).toBe(
      'Review #264 · OpenCode Go refused its sign-in, so its lead ran on Claude Code.',
    )
    expect(runWords(automationRun({ subject: null, task: null, reason: 'Found 2 new pull requests; 1 more waits' }))).toBe(
      'Found 2 new pull requests; 1 more waits',
    )
    expect(runWords(automationRun({ state: 'nothing', reason: 'No new pull requests' }))).toBe('No new pull requests')
    expect(runWords(automationRun({ state: 'nothing' }))).toBe('Nothing to do')
    expect(runWords(automationRun({ state: 'failed', reason: 'GitHub didn’t answer' }))).toBe('GitHub didn’t answer')
    expect(runWords(automationRun({ state: 'failed' }))).toBe('Failed')
    expect(runWords(automationRun({ state: 'missed' }))).toBe('Missed while the Mac slept')
    expect(runWords(automationRun({ state: 'missed', reason: 'Althar was closed' }))).toBe('Althar was closed')
    expect(runWords(automationRun({ state: 'skipped' }))).toBe('Skipped')
    expect(runWords(automationRun({ state: 'skipped', reason: 'Its last run was still going' }))).toBe('Its last run was still going')
    expect(runWords(automationRun({ state: 'running' }))).toBe('Running · Review #264')
    expect(runWords(automationRun({ state: 'running', subject: null, task: null }))).toBe('Running')
    expect(runWords(automationRun({ state: 'starting' }))).toBe('Starting')
  })

  it('draws each as the kit’s mark, starting as running', () => {
    expect((['starting', 'running', 'made', 'nothing', 'failed', 'missed', 'skipped'] as const).map((state) => runStateOf(state))).toEqual([
      AutomationRunState.Starting,
      AutomationRunState.Running,
      AutomationRunState.Made,
      AutomationRunState.Nothing,
      AutomationRunState.Failed,
      AutomationRunState.Missed,
      AutomationRunState.Skipped,
    ])
    expect(markOf(automationRun({ at: local(29, 9, 2).toISOString() }), NOON)).toEqual({
      id: 'occ1',
      state: AutomationRunState.Made,
      at: 'Today 9:02',
      words: 'Review #264',
    })
  })
})

describe('where an automation stands', () => {
  const next = local(30, 9).toISOString()
  it('shows a blocked task as needing the person, even after a newer slot was skipped', () => {
    const run = automationRun({ state: 'running' })
    const waiting = { ...run, task: { ...run.task!, needsYou: true } }
    const one = automationSummary({ latest: [automationRun({ state: 'skipped', task: null }), waiting] })
    expect(standingOf(one, false, NOON)).toMatchObject({ tone: 'yours', paused: false, words: 'Needs you', dot: 'yours' })
    expect(markOf(waiting, NOON).state).toBe(AutomationRunState.NeedsYou)
    expect(runWords(waiting)).toBe(`Needs you · ${waiting.task.title}`)
    expect(needsYou([one])).toBe(true)
    expect(standingOf({ ...one, latest: [{ ...waiting, task: { ...waiting.task, needsYou: false } }] }, false, NOON).tone).toBe('live')
  })

  it('is off until turned on, paused by itself or the person or with every other, running, or on with when it runs next', () => {
    const one = automationSummary({ nextAt: next })
    expect(standingOf({ ...one, state: 'proposed' }, false, NOON)).toEqual({
      tone: 'quiet',
      paused: false,
      words: 'Off until you turn it on',
      status: 'Off until you turn it on',
      dot: 'off',
    })
    expect(standingOf({ ...one, state: 'paused', pausedBy: 'itself' }, false, NOON)).toMatchObject({
      tone: 'yours',
      words: 'Paused itself',
      dot: 'yours',
    })
    expect(standingOf({ ...one, state: 'paused', pausedBy: 'person' }, false, NOON)).toMatchObject({
      tone: 'paused',
      paused: true,
      words: 'Paused',
    })
    expect(standingOf(one, true, NOON)).toMatchObject({ tone: 'paused', words: 'Paused', status: 'All paused' })
    expect(
      standingOf({ ...one, latest: [automationRun({ state: 'running', at: local(29, 9, 21).toISOString() })] }, false, NOON),
    ).toMatchObject({
      tone: 'live',
      words: 'Running since 9:21',
    })
    expect(
      standingOf({ ...one, latest: [automationRun({ state: 'starting', at: local(28, 23).toISOString() })] }, false, NOON),
    ).toMatchObject({
      words: 'Running since Yesterday 23:00',
    })
    expect(standingOf(one, false, NOON)).toMatchObject({
      tone: 'quiet',
      words: 'Next tomorrow 9:00',
      status: 'Runs next tomorrow at 9:00',
      dot: 'on',
    })
    expect(standingOf({ ...one, nextAt: null }, false, NOON)).toMatchObject({ words: 'On', status: 'On' })
    // On as something happens, it has no next time: it watches for it.
    const coming = { ...one, nextAt: null, schedule: { every: 'checksFailed' as const } }
    expect(standingOf(coming, false, NOON)).toEqual({
      tone: 'quiet',
      paused: false,
      words: 'Watching',
      status: 'Watching',
      dot: 'on',
    })
    expect(standingOf({ ...coming, state: 'paused', pausedBy: 'person' }, false, NOON)).toMatchObject({ words: 'Paused' })
  })

  it('lists the one that paused itself first, and none deleted; and says when one waits on the person', () => {
    const itself = automationSummary({ id: 'auto2', state: 'paused', pausedBy: 'itself' })
    const gone = automationSummary({ id: 'auto3', state: 'deleted' })
    expect(inOrder([automationSummary(), gone, itself]).map((one) => one.id)).toEqual(['auto2', 'auto1'])
    expect(needsYou([automationSummary(), itself])).toBe(true)
    expect(needsYou([automationSummary(), { ...itself, pausedBy: 'person' }])).toBe(false)
  })
})

describe('what each run does', () => {
  it('ends as the menu says, keeping a task’s reviewer, and says it in words', () => {
    const reviewer = { agentId: 'codex', model: null, effort: null }
    expect(endsValueOf({ kind: 'review' })).toBe('review')
    expect(endsValueOf({ kind: 'task', review: null, end: null })).toBe('none')
    expect(endsValueOf({ kind: 'task', review: null, end: 'draft' })).toBe('draft')
    expect(workOf('ready', { kind: 'task', review: reviewer, end: null })).toEqual({ kind: 'task', review: reviewer, end: 'ready' })
    expect(workOf('none', { kind: 'review' })).toEqual({ kind: 'task', review: null, end: null })
    expect(workOf('review', { kind: 'task', review: reviewer, end: 'draft' })).toEqual({ kind: 'review' })
    expect(endsWords({ kind: 'task', review: null, end: null }, FIRST)).toBe('Nothing leaves this Mac')
    expect(endsWords({ kind: 'review' }, FIRST)).toBe('Review each new pull request')
    expect(endsWords({ kind: 'review' }, { every: 'checksFailed' })).toBe('Review the pull request')
    expect(endsInPullRequest({ kind: 'task', review: null, end: 'draft' })).toBe(true)
    expect(endsInPullRequest({ kind: 'task', review: null, end: null })).toBe(false)
    expect(endsInPullRequest({ kind: 'review' })).toBe(false)
  })

  it('offers a review where a run can be one: at a time, of each new pull request; as something happens to one, of it', () => {
    const values = (schedule: Parameters<typeof endsFor>[0]) => endsFor(schedule).map((end) => end.value)
    expect(values(FIRST)).toEqual(['none', 'draft', 'ready', 'review'])
    expect(endsFor(FIRST).at(-1)?.label).toBe('Review each new pull request')
    expect(values({ every: 'pullRequestOpened' })).toEqual(['none', 'draft', 'ready', 'review'])
    expect(endsFor({ every: 'pullRequestMerged' }).at(-1)?.label).toBe('Review the pull request')
    expect(values({ every: 'branchChecksFailed' })).toEqual(['none', 'draft', 'ready'])
    expect(values(BUG)).toEqual(['none', 'draft', 'ready'])
  })

  it('keeps what a run does on a new schedule where it can, a review’s choices only where they hold', () => {
    const scoped = { kind: 'review', reviewRequested: true, newPushes: true } as const
    const task = { kind: 'task', review: null, end: 'draft' } as const
    expect(workOn(FIRST, scoped)).toBe(scoped)
    expect(workOn({ every: 'pullRequestOpened' }, scoped)).toBe(scoped)
    expect(workOn({ every: 'checksFailed' }, scoped)).toEqual({ kind: 'review' })
    // On the default branch or an issue a run can only be a task: a new one's.
    expect(workOn({ every: 'branchPushed' }, scoped)).toEqual(FIRST_WORK)
    expect(workOn(BUG, { kind: 'review' })).toEqual({ kind: 'task', review: null, end: null })
    expect(workOn(BUG, task)).toBe(task)
    expect(workOn({ every: 'checksFailed' }, task)).toBe(task)
  })

  it('tells leads apart by agent, model and effort', () => {
    const lead = { agentId: 'claude-code', model: null, effort: null }
    expect(sameStep(lead, { agentId: 'claude-code', model: null })).toBe(true)
    expect(sameStep(lead, { ...lead, effort: 'high' })).toBe(false)
    expect(sameStep(lead, null)).toBe(false)
    expect(sameStep(null, null)).toBe(true)
  })

  it('says its limits in words, with its pull requests where it opens them', () => {
    expect(limitWords(definition()).map(([name]) => name)).toEqual([
      'Pull requests to review',
      'Review new pushes',
      'Allow everything',
      'Stops after',
      'If the Mac is asleep',
      'Agent places',
      'If it fails',
    ])
    const change = definition({ work: { kind: 'task', review: null, end: 'draft' }, allowEverything: false, minutes: 90, late: 'skip' })
    expect(limitWords(change)).toEqual([
      ['Allow everything', text.allowEverythingOff],
      ['Stops after', '1½ hours'],
      ['If the Mac is asleep', 'Skip it, and wait for the next time'],
      ['Agent places', text.placesWords],
      ['If it fails', text.failsWords],
      ['Open pull requests', 'Five at most'],
    ])
    expect(limitWords(definition())).toContainEqual(['Pull requests to review', 'Every pull request'])
    expect(limitWords(definition())).toContainEqual(['Review new pushes', 'Off'])
    expect(limitWords(definition({ work: { kind: 'review', newPushes: true } }))).toContainEqual(['Review new pushes', 'On'])
    expect(limitWords(definition({ work: { kind: 'review', reviewRequested: true } }))).toContainEqual([
      'Pull requests to review',
      'Only those that ask for my review',
    ])
    expect(limitWords(definition())).toContainEqual(['Allow everything', `On. ${text.allowEverythingNote}`])
    // One that runs as something happens finds what happened while the computer slept once it wakes: nothing to say of it.
    expect(limitWords(definition({ schedule: { every: 'pullRequestOpened' } })).map(([name]) => name)).toEqual([
      'Pull requests to review',
      'Review new pushes',
      'Allow everything',
      'Stops after',
      'Agent places',
      'If it fails',
    ])
    // A review of the one pull request something happened to has no choice of which, or of new pushes.
    expect(limitWords(definition({ schedule: { every: 'checksFailed' } })).map(([name]) => name)).toEqual([
      'Allow everything',
      'Stops after',
      'Agent places',
      'If it fails',
    ])
  })

  it('offers how long a run may work, with the time it has where it is none of them', () => {
    expect(minuteChoices(45).map((choice) => choice.label)).toEqual(['15 minutes', '30 minutes', '45 minutes', '1½ hours', '2 hours'])
    expect(minuteChoices(60).map((choice) => [choice.value, choice.label])).toContainEqual(['60', '1 hour'])
    expect(minuteChoices(240).at(-1)).toEqual({ value: '240', label: '4 hours' })
  })
})

describe('a new automation', () => {
  it('starts blank, every weekday at 9:00, ending on this Mac with no reviewer, with every limit’s default, in the zone it is made in', () => {
    const lead = { agentId: 'codex', model: 'gpt-5.2-codex', effort: 'high' }
    expect(blankDefinition(lead, 'Europe/Budapest')).toEqual({
      name: '',
      prompt: '',
      schedule: { every: 'week', days: [1, 2, 3, 4, 5], at: '09:00' },
      zone: 'Europe/Budapest',
      lead,
      work: { kind: 'task', review: null, end: null },
      allowEverything: true,
      minutes: 45,
      late: 'once',
    })
    expect(blankDefinition(lead).zone).toBe(Intl.DateTimeFormat().resolvedOptions().timeZone)
  })

  it('is led by the person’s latest planned task’s lead, while its agent can work; else the first agent’s own', () => {
    const planned = (agentId: string) =>
      items.card(
        card({
          plan: {
            id: 'pln1',
            steps: [{ key: 'implement', agentId, model: 'm', effort: 'low', skipped: false }],
            startsAt: null,
            reason: null,
            end: null,
          },
        }),
      )
    expect(usualLead([planned('claude-code'), planned('codex')], agents)).toEqual({ agentId: 'codex', model: 'm', effort: 'low' })
    expect(usualLead([planned('codex'), planned('gone')], agents)).toEqual({ agentId: 'codex', model: 'm', effort: 'low' })
    expect(usualLead([items.says('Hello')], agents)).toEqual({ agentId: 'claude-code', model: null, effort: null })
    expect(usualLead([], [])).toEqual({ agentId: 'claude-code', model: null, effort: null })
  })
})
