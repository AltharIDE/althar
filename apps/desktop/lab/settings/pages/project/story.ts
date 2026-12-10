/*
 * A project's past, as the lab makes it up for the head of General: when it began, and how many of its tasks merged on
 * each of the last 26 weeks' days. No read a client can make keeps either yet; the same project tells the same story at
 * every load.
 */

const DAY = 86_400_000
export const WEEKS = 26

export interface Day {
  readonly at: Date
  readonly merged: number
}

export interface Story {
  readonly since: Date
  /** Monday first, the last week ending today. */
  readonly days: ReadonlyArray<Day>
  readonly merged: number
  readonly lastMonth: number
  /** Merged each week, oldest first. */
  readonly weeks: ReadonlyArray<number>
  readonly best: Day
}

const seeded = (seed: string) => {
  let a = [...seed].reduce((sum, one) => (sum * 31 + one.charCodeAt(0)) >>> 0, 7)
  return () => {
    a = (a + 0x6d2b79f5) >>> 0
    let t = a
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4_294_967_296
  }
}

export const storyOf = (projectId: string, now = new Date()): Story => {
  const random = seeded(projectId)
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate())
  const monday = (today.getDay() + 6) % 7
  const first = new Date(today.getTime() - ((WEEKS - 1) * 7 + monday) * DAY)
  const count = (WEEKS - 1) * 7 + monday + 1
  // A quiet week in summer, and more merged as the project grows.
  const quiet = 9
  const days = Array.from({ length: count }, (_, index): Day => {
    const at = new Date(first.getTime() + index * DAY)
    const week = Math.floor(index / 7)
    const weekend = at.getDay() === 0 || at.getDay() === 6
    const grown = 0.6 + (index / count) * 1.6
    const merged = week === quiet ? 0 : Math.max(0, Math.round((weekend ? random() * 1.4 - 0.6 : random() * 4.2) * grown))
    return { at, merged }
  })
  const weeks = Array.from({ length: WEEKS }, (_, week) => days.slice(week * 7, week * 7 + 7).reduce((sum, one) => sum + one.merged, 0))
  return {
    since: new Date(today.getTime() - 271 * DAY),
    days,
    merged: days.reduce((sum, one) => sum + one.merged, 0),
    lastMonth: days.slice(-30).reduce((sum, one) => sum + one.merged, 0),
    weeks,
    best: days.reduce((best, one) => (one.merged > best.merged ? one : best)),
  }
}
