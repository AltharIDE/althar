import { AutomationDefinition, scheduleInLine } from '@althar/contracts'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'
import { Option, Schema } from 'effect'

import { briefOf, titleOf, widens } from '../../../src/workflow/tasks/automations'
import { partsOf } from '../../../src/workspace/tasks/automated'

/*
 * What an automation is, for the Rust to read, keep and compare as the TypeScript does
 * (apps/runtime/crates/workflow/tests/automations.rs): which definitions its schema takes, how each is kept and when it
 * says it runs, which change of one waits for the person to turn it on again, and what a run's task is called and its lead told.
 */

const FILE = new URL('../../../../../apps/runtime/crates/workflow/tests/vectors/automations.json', import.meta.url)
const RUNS = new URL('../../../../../apps/runtime/crates/workflow/tests/vectors/automationRuns.json', import.meta.url)

const decoded = Schema.decodeUnknownOption(AutomationDefinition)

const NIGHTLY = {
  late: 'once',
  name: 'Nightly dependency bump',
  prompt: 'Bump the dependencies.',
  schedule: { every: 'week', days: [1, 2, 3, 4, 5, 6, 7], at: '02:00' },
  zone: 'Europe/London',
  lead: { effort: 'high', agentId: 'claude-code', model: null },
  work: { kind: 'task', review: { agentId: 'codex', model: null, effort: null }, end: 'draft' },
  allowEverything: true,
  minutes: 45,
}
const only = (every: string, field: string, match: string, value: string) => ({ every, only: [{ value, match, field }] })
const many = (count: number) => Array.from({ length: count }, () => ({ field: 'title', match: 'is', value: 'x' }))

const SCHEDULES: Readonly<Record<string, unknown>> = {
  'every day in the morning': { every: 'week', days: [7, 1, 2, 3, 4, 5, 6], at: '06:00' },
  'every weekday': { at: '09:30', days: [1, 2, 3, 4, 5], every: 'week' },
  'every weekend': { every: 'week', days: [6, 7], at: '10:00' },
  'two days, one said twice': { every: 'week', days: [4, 1, 4], at: '17:05' },
  'no day': { every: 'week', days: [], at: '09:00' },
  'an eighth day': { every: 'week', days: [8], at: '09:00' },
  'a time of one digit': { every: 'week', days: [1], at: '9:00' },
  'midnight said as the day’s end': { every: 'week', days: [1], at: '24:00' },
  'a time with a space': { every: 'week', days: [1], at: '09:00 ' },
  'each hour': { every: 'hour', minute: 0 },
  'each hour, a little past': { every: 'hour', minute: 5, at: '09:00' },
  'each hour, past its end': { every: 'hour', minute: 60 },
  'half a minute': { every: 'hour', minute: 1.5 },
  'one this workspace doesn’t know': { every: 'fortnight' },
  none: null,
  'an event': { every: 'pullRequestOpened', label: 'not kept' },
  'an event narrowed by nothing': { every: 'branchPushed', only: [] },
  'an event narrowed': only('checksFailed', 'check', 'contains', ' e2e '),
  'an event narrowed twice': {
    every: 'pullRequestCommented',
    only: [
      { field: 'commenter', match: 'isNot', value: 'bot' },
      { field: 'comment', match: 'excludes', value: 'draft' },
    ],
  },
  'an event narrowed by a pattern': only('issueOpened', 'title', 'matches', '^(fix|bug)'),
  'a pattern that isn’t one': only('issueOpened', 'title', 'matches', '(fix'),
  'the same words, not as a pattern': only('issueOpened', 'title', 'is', '(fix'),
  'a filter on what the event hasn’t': only('branchPushed', 'title', 'is', 'x'),
  'a filter on nothing': only('issueOpened', 'title', 'is', ' \u00a0'),
  'ten filters': { every: 'mentioned', only: many(10) },
  'eleven filters': { every: 'mentioned', only: many(11) },
  'a label': { every: 'issueLabeled', label: ' needs triage ' },
  'part of a label': { every: 'issueLabeled', match: 'contains', label: 'bug', only: [] },
  'a label’s pattern': { every: 'issueLabeled', label: '^p[01]$', match: 'matches' },
  'a label’s pattern that isn’t one': { every: 'issueLabeled', label: '[', match: 'matches' },
  'a label compared as none is': { every: 'issueLabeled', label: 'bug', match: 'excludes' },
  'a label of spaces': { every: 'issueLabeled', label: '  ' },
  'no label': { every: 'issueLabeled' },
  'a label as long as may be': { every: 'issueLabeled', label: 'x'.repeat(100) },
  'a longer label': { every: 'issueLabeled', label: 'x'.repeat(101) },
}

const CHANGES: Readonly<Record<string, unknown>> = {
  'a night’s': {},
  'one with more than its schema names': { colour: 'olive', lead: { agentId: 'codex', model: 'one', colour: 'olive' } },
  'a shorter time': { minutes: 30 },
  'a longer time': { minutes: 46 },
  'a time too short': { minutes: 4 },
  'a time too long': { minutes: 241 },
  'a name': { name: 'Bump' },
  'no name': { name: '' },
  'a name too long': { name: 'x'.repeat(61) },
  'a shorter time and another prompt': { minutes: 30, prompt: 'Bump everything, and merge it.' },
  'another lead': { lead: { agentId: 'codex', model: null } },
  'no word of the lead’s effort': { lead: { agentId: 'claude-code', model: null } },
  'no reviewer': { work: { kind: 'task', review: null, end: 'draft' } },
  'its reviewer’s effort unsaid': { work: { kind: 'task', review: { agentId: 'codex', model: null }, end: 'draft' } },
  'a pull request ready for review': { work: { ...NIGHTLY.work, end: 'ready' } },
  reviews: { work: { newPushes: true, kind: 'review', reviewRequested: true, end: 'draft' } },
  'reviews that say no': { work: { kind: 'review', newPushes: false } },
  'asking first': { allowEverything: false },
  'a late one skipped': { late: 'skip' },
  'another zone': { zone: 'UTC' },
}

describe('the vectors the Rust reads', () => {
  const { vector, kept } = vectors(FILE)
  afterAll(kept)

  const nightly = Option.getOrThrow(decoded(NIGHTLY))
  const held = (name: string, to: unknown) =>
    it(name, () => {
      const given = { ...NIGHTLY, ...(to as object) }
      const read = Option.getOrNull(decoded(given))
      vector(
        name,
        { was: NIGHTLY, given },
        read === null ? null : { name: read.name, parts: partsOf(read), says: scheduleInLine(read.schedule), waits: widens(nightly, read) },
      )
    })
  for (const [name, schedule] of Object.entries(SCHEDULES)) held(name, { schedule })
  for (const [name, change] of Object.entries(CHANGES)) held(name, change)
})

describe('the vectors of its runs the Rust reads', () => {
  const { vector, kept } = vectors(RUNS)
  afterAll(kept)

  const held = (
    name: string,
    more: object,
    due: string,
    zone: string,
    lateBy = 0,
    on?: { readonly title: string; readonly said: string; readonly url: string },
  ) =>
    it(name, () => {
      const given = { ...NIGHTLY, ...more }
      const definition = Option.getOrThrow(decoded(given))
      const [from, at] = [Date.parse(due), Date.parse(due) + lateBy]
      const subject = on === undefined ? undefined : { ...on, key: 'one', named: on.url, head: null }
      vector(
        name,
        { given, due: from, at, zone, ...(on === undefined ? {} : { on }) },
        { title: titleOf(definition.name, from, zone, on?.title), brief: briefOf(definition, from, at, zone, subject) },
      )
    })
  const long = 'Every Friday, write the release notes from what merged this week'
  held('a night’s, on time', {}, '2026-10-21T01:00:00Z', 'Europe/London')
  held('five minutes late, which is on time', {}, '2026-10-21T01:00:00Z', 'Europe/London', 5 * 60_000)
  held('seven hours late', {}, '2026-10-21T01:00:00Z', 'Europe/London', 7 * 3_600_000)
  held('late over midnight, on the last of September', {}, '2026-09-30T22:58:00Z', 'Europe/London', 10 * 60_000)
  held('late as the clocks go forward', {}, '2026-03-29T00:55:00Z', 'Europe/London', 10 * 60_000)
  held('late as the clocks go back', {}, '2026-10-25T00:55:00Z', 'Europe/London', 10 * 60_000)
  held('the last of February, where it is tomorrow already', {}, '2024-02-29T20:00:00Z', 'Asia/Tokyo')
  held('the last day of a year', {}, '2025-12-31T09:00:00Z', 'UTC')
  held('asking first', { allowEverything: false, prompt: '  Look around.\n' }, '2026-06-02T09:07:00Z', 'America/New_York')
  held('a name cut at a word', { name: long.slice(0, 60) }, '2026-10-23T15:00:00Z', 'UTC')
  held('a name of one long word', { name: 'x'.repeat(60) }, '2026-10-23T15:00:00Z', 'UTC')
  held('a name cut inside a pair', { name: `${'x'.repeat(50)}😀😀😀` }, '2026-10-03T15:00:00Z', 'UTC')
  held('a name that just fits', { name: 'x'.repeat(52) }, '2026-10-23T15:00:00Z', 'UTC')
  held('each hour', { schedule: { every: 'hour', minute: 5 } }, '2026-05-01T00:05:00Z', 'UTC')
  const happened = (name: string, more: object, title: string, said: string, url: string) =>
    held(name, { schedule: { every: 'pullRequestOpened' }, ...more }, '2026-05-01T00:05:00Z', 'UTC', 0, { title, said, url })
  const page = 'https://github.test/kestrel/api/pull/12'
  happened('on what happened', {}, '#12 Fix it', 'Pull request #12 (titled “Fix it”) was opened by sam.', page)
  happened('its page said already', {}, '#12 Fix it', `sam commented on pull request #12 (titled “Fix it”) (${page}).`, page)
  happened('on what has no page', { schedule: { every: 'branchPushed' } }, 'main at abc1234', 'main of kestrel/api got new commits.', '')
  happened('on a title cut at a word', { name: 'Triage' }, `#12 ${'Mend the export '.repeat(5)}`, 'It was opened.', page)
  happened('on a title of one long word', { name: 'x'.repeat(60) }, '#12 Fix it', 'It was opened.', page)
})
