import type { DiffRanges, DiffRound } from '@althar/contracts'
import type { ChangeRangeRound, ChangeViewRange } from '@althar/ui/outputs'

import { past } from '../../../shared/words/time'
import { type ChangesRange, roundKey, SINCE_SEEN } from './useChanges'

/*
 * What the task's diff is measured from, as its Changes view says it (decisions: desktop-app § A diff since you
 * looked): each round by what it was asked, the person's words or a review's findings, and when; and why a point
 * isn't offered, in a line.
 */

const findings = (count: number) => (count === 1 ? '1 finding' : `${count} findings`)
const comments = (count: number) => (count === 1 ? '1 comment' : `${count} comments`)

/** A round as the choice names it, in the menu and in the line. */
export const roundWords = (round: DiffRound, now: Date = new Date()): ChangeRangeRound => {
  const when = past(round.at, now)
  const key = roundKey(round.turn)
  switch (round.ask.kind) {
    case 'person': {
      const { text, comments: count } = round.ask
      if (text === '' && count > 0) return { key, label: `You: ${comments(count)} on lines`, since: `since your ${comments(count)}`, when }
      return { key, label: `You: ${text}`, since: `since “${text}”`, when }
    }
    case 'review':
      return round.ask.findings === 0
        ? { key, label: 'Review', since: 'since the review', when }
        : { key, label: `Review: ${findings(round.ask.findings)}`, since: `since the review’s ${findings(round.ask.findings)}`, when }
    case 'news':
      return { key, label: round.ask.text, since: `since “${round.ask.text}”`, when }
    default:
      return { key, label: 'A round', since: 'since a round', when }
  }
}

/** Why a point isn't offered, in a line. */
export const missingWords = (missing: DiffRanges['missing']): string | null => {
  switch (missing) {
    case null:
      return null
    case 'local':
      return 'Only the whole change: Althar keeps no turns’ files in a folder of your own.'
    case 'unkept':
      return 'Some points aren’t offered: Althar didn’t keep the files of their turns.'
    case 'moved':
      return 'Some points aren’t offered: the task’s folders moved since.'
    case 'gone':
      return 'Only the whole change: one of the task’s folders is gone, so what changed in it since can’t be read.'
    default:
      return 'Some points aren’t offered here.'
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
