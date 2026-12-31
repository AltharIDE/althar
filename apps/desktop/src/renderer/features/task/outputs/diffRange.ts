import type { DiffRanges, DiffRound } from '@althar/contracts'
import type { ChangeRangeRound, ChangeViewRange } from '@althar/ui/outputs'
import { words } from '@althar/words'

import { past } from '../../../shared/words/time'
import { type ChangesRange, roundKey, SINCE_SEEN } from './useChanges'

/*
 * What the task's diff is measured from, as its Changes view says it (decisions: desktop-app § A diff since you
 * looked): each round by what it was asked, the person's words or a review's findings, and when; and why a point
 * isn't offered, in a line.
 */

/** A round as the choice names it, in the menu and in the line. */
export const roundWords = (round: DiffRound, now: Date = new Date()): ChangeRangeRound => {
  const when = past(round.at, now)
  const key = roundKey(round.turn)
  const t = words.app.task.diffRange
  switch (round.ask.kind) {
    case 'person': {
      const { text, comments: count } = round.ask
      if (text === '' && count > 0) return { key, label: t.yourComments(count), since: t.sinceYourComments(count), when }
      return { key, label: t.yourWords(text), since: t.sinceWords(text), when }
    }
    case 'review':
      return round.ask.findings === 0
        ? { key, label: t.review, since: t.sinceReview, when }
        : { key, label: t.reviewFindings(round.ask.findings), since: t.sinceReviewFindings(round.ask.findings), when }
    case 'news':
      return { key, label: round.ask.text, since: t.sinceWords(round.ask.text), when }
    default:
      return { key, label: t.round, since: t.sinceRound, when }
  }
}

/** Why a point isn't offered, in a line. */
export const missingWords = (missing: DiffRanges['missing']): string | null => {
  const t = words.app.task.diffRange.missing
  switch (missing) {
    case null:
      return null
    case 'local':
    case 'unkept':
    case 'moved':
    case 'gone':
      return t[missing]
    default:
      return t.other
  }
}

/** The task's range, as its Changes view takes it: the choice, when what it is measured from was, and what it holds. */
export const viewedRange = (range: ChangesRange, now: Date = new Date()): ChangeViewRange => {
  const rounds = (range.ranges?.rounds ?? []).map((round) => roundWords(round, now))
  const seen = range.ranges?.seen ?? null
  const when =
    range.value === SINCE_SEEN
      ? seen === null
        ? null
        : past(seen.at, now)
      : (rounds.find((round) => round.key === range.value)?.when ?? null)
  return {
    value: range.value,
    seen: seen === null ? null : { when: past(seen.at, now) },
    rounds,
    missing: missingWords(range.ranges?.missing ?? null),
    when,
    earlier: range.since?.earlier ?? 0,
    reading: range.since === null,
    failed: range.failed,
    onChange: range.pick,
  }
}
