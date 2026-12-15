import { datesIn, words } from '@althar/words'
import { useCallback, useState, useSyncExternalStore } from 'react'

/*
 * Times as the thread says them: "just now", "4m ago", "2h ago", then the
 * date. The kit's components take them already written. A time that isn't
 * one, such as an empty one, says nothing: never "Invalid Date" or "NaN".
 */

/** Whether each is a time a date can be read from. */
const known = (...isos: ReadonlyArray<string>) => isos.every((iso) => !Number.isNaN(new Date(iso).getTime()))

/**
 * A day and its month (12 Oct), as the date's `toLocaleDateString` says it, from one formatter made once: making one
 * for each date, as that does, takes a fifth of a millisecond, and a project's thread and board say a hundred at once.
 * It keeps the time zone and the language it found when made: where the system's time zone changes while the app runs,
 * a date near midnight can say the day before or after, and where its language changes, the month keeps the old one's
 * name, until the app is reloaded, where `toLocaleDateString` would follow either change.
 */
let dayMonth: Intl.DateTimeFormat | undefined
/**
 * What each day was said as, by the day: a long thread says the same few days for each of its thousands of messages, each
 * time its rounds are made again, and saying one takes a microsecond or two. Days are few, but a window open for years
 * would keep them all: past `DAYS_KEPT`, it starts again.
 */
const daysSaid = new Map<number, string>()
const DAYS_KEPT = 1_000
const dayAndMonth = (at: Date) => {
  const day = at.getFullYear() * 512 + at.getMonth() * 32 + at.getDate()
  const said = daysSaid.get(day)
  if (said !== undefined) return said
  if (daysSaid.size >= DAYS_KEPT) daysSaid.clear()
  const saying = (dayMonth ??= new Intl.DateTimeFormat(datesIn, { day: 'numeric', month: 'short' })).format(at)
  daysSaid.set(day, saying)
  return saying
}

export const ago = (iso: string, now: Date = new Date()): string => {
  // Read once: a thread asks this of each of its messages.
  const at = Date.parse(iso)
  if (Number.isNaN(at)) return ''
  const then = new Date(at)
  const seconds = Math.max(0, Math.round((now.getTime() - at) / 1000))
  if (seconds < 45) return words.app.shared.time.justNow
  const minutes = Math.round(seconds / 60)
  if (minutes < 60) return words.app.shared.time.minutesAgo(minutes)
  const hours = Math.round(minutes / 60)
  if (hours < 24) return words.app.shared.time.hoursAgo(hours)
  return dayAndMonth(then)
}

/** When something comes back, as a clock says it: the time, and the day where it isn't today. */
export const clock = (iso: string, now: Date = new Date()): string => {
  if (!known(iso)) return ''
  const at = new Date(iso)
  const time = at.toLocaleTimeString(datesIn, { hour: 'numeric', minute: '2-digit' })
  if (at.toDateString() === now.toDateString()) return time
  // A weekday names a coming day; a past one would read as the next such day, so it gets its date.
  const ahead = at.getTime() - now.getTime()
  const soon = ahead >= 0 && ahead < 6 * 24 * 60 * 60 * 1000
  return words.app.shared.time.dayAt(at.toLocaleDateString(datesIn, soon ? { weekday: 'short' } : { day: 'numeric', month: 'short' }), time)
}

/**
 * When something was, as a line that looks back says it: the time today, yesterday's with the word, a weekday's within
 * the week past, and its date before that. A past weekday reads as the last one, looking back.
 */
export const past = (iso: string, now: Date = new Date()): string => {
  if (!known(iso)) return ''
  const at = new Date(iso)
  const time = at.toLocaleTimeString(datesIn, { hour: 'numeric', minute: '2-digit' })
  const midnight = new Date(now)
  midnight.setHours(0, 0, 0, 0)
  const day = 24 * 60 * 60 * 1000
  const said = words.app.shared.time
  if (at.getTime() >= midnight.getTime()) return time
  if (at.getTime() >= midnight.getTime() - day) return said.yesterdayAt(time)
  if (at.getTime() >= midnight.getTime() - 6 * day) return said.dayAt(at.toLocaleDateString(datesIn, { weekday: 'long' }), time)
  return said.dayAt(at.toLocaleDateString(datesIn, { day: 'numeric', month: 'short' }), time)
}

/**
 * How long until a time, as a plan window's reset says it: "in 45m", "in 2h 10m", "in 1d 3h". Whole minutes, rounded up so
 * it never says 0 before it arrives; from a day, days and hours. Null for a time that isn't one or has passed.
 */
export const timeLeft = (iso: string, now: Date = new Date()): string | null => {
  if (!known(iso)) return null
  const ms = new Date(iso).getTime() - now.getTime()
  if (ms <= 0) return null
  const minutes = Math.ceil(ms / 60_000)
  if (minutes < 60) return words.app.shared.time.inMinutes(minutes)
  const hours = Math.floor(minutes / 60)
  const rest = minutes % 60
  if (hours < 24) return words.app.shared.time.inHours(hours, rest)
  const days = Math.floor(hours / 24)
  const more = hours % 24
  return words.app.shared.time.inDays(days, more)
}

/** How long something took, from two instants: "12s", "3m 5s", "1h 4m". */
export const took = (from: string, to: string): string => tookBetween(Date.parse(from), Date.parse(to))

/** As `took`, from two instants already read, in milliseconds: nothing where either isn't one. */
export const tookBetween = (from: number, to: number): string => {
  if (Number.isNaN(from) || Number.isNaN(to)) return ''
  const seconds = Math.max(0, Math.round((to - from) / 1000))
  if (seconds < 60) return words.app.shared.time.seconds(seconds)
  const minutes = Math.floor(seconds / 60)
  if (minutes < 60) return words.app.shared.time.minutesSeconds(minutes, seconds % 60)
  return words.app.shared.time.hoursMinutes(Math.floor(minutes / 60), minutes % 60)
}

/** How long something has run, as a board's card says it: "40s", "6m", "1h 4m", "6d 3h". */
export const running = (from: string, now: string): string => {
  if (!known(from, now)) return ''
  const minutes = Math.floor(Math.max(0, new Date(now).getTime() - new Date(from).getTime()) / 60_000)
  if (minutes < 1) return took(from, now)
  if (minutes < 60) return words.app.shared.time.minutes(minutes)
  const hours = Math.floor(minutes / 60)
  if (hours < 24) return words.app.shared.time.hoursMinutes(hours, minutes % 60)
  return words.app.shared.time.daysHours(Math.floor(hours / 24), hours % 24)
}

/**
 * How long something has run, for a place meant to be glanced at, as the board: "just now" for its first minute, then as
 * `running` says it, so the words change once a minute rather than with every second.
 */
export const runningCalmly = (from: string, now: string): string => {
  if (!known(from, now)) return ''
  return new Date(now).getTime() - new Date(from).getTime() < 60_000 ? words.app.shared.time.justNow : running(from, now)
}

/** The paces the time is read at: each second, for how long something has worked; each minute, for how long ago it was. */
export const SECOND = 1000
export const MINUTE = 60_000

/*
 * One clock for the window: each pace has one timer, however many places read
 * it, so what says the time moves on in the same frame, drawn once, and only
 * where it is read. One that starts reading it reads it from now.
 */
interface Pace {
  /** The time it last said: null before anything read it. */
  now: string | null
  readonly listeners: Set<() => void>
  timer: ReturnType<typeof setInterval> | undefined
  /** Said again from now at once, for a place that starts reading it. */
  soon: ReturnType<typeof setTimeout> | undefined
}

const paces = new Map<number, Pace>()

const paceOf = (every: number): Pace => {
  const known = paces.get(every)
  if (known !== undefined) return known
  const pace: Pace = { now: null, listeners: new Set(), timer: undefined, soon: undefined }
  paces.set(every, pace)
  return pace
}

const fresh = () => new Date().toISOString()

const tick = (pace: Pace) => {
  clearTimeout(pace.soon)
  pace.soon = undefined
  pace.now = new Date().toISOString()
  for (const listener of pace.listeners) listener()
}

/** Reads a pace: it ticks while anything does, and says the time from now to each place that starts. */
const listen = (every: number, listener: () => void) => {
  const pace = paceOf(every)
  pace.listeners.add(listener)
  if (pace.timer === undefined) {
    pace.now = fresh()
    pace.timer = setInterval(() => tick(pace), every)
  } else {
    // A screen kept hidden a while (`KeptScreens`) says how long ago from now as it shows again, not from the last tick.
    pace.soon ??= setTimeout(() => tick(pace), 0)
  }
  return () => {
    pace.listeners.delete(listener)
    if (pace.listeners.size > 0) return
    clearInterval(pace.timer)
    clearTimeout(pace.soon)
    pace.timer = undefined
    pace.soon = undefined
  }
}

/** Not ticking: nothing to hear. */
const idle = () => () => {}

/** The later of two times, as ISO strings say them; the second where the first is unknown. */
const later = (one: string | null, other: string) => (one !== null && one > other ? one : other)

/**
 * The time now, as an ISO string, again each second while `ticking`: for how
 * long a running turn has worked. `every` slows it, for what only says how
 * many minutes or hours ago something was. While it ticks it reads its pace's
 * one clock (above); stopped, it keeps the time it last said, and before it
 * ever ticked, the time it was first drawn.
 */
export const useNow = (ticking: boolean, every = SECOND): string => {
  const [held, setHeld] = useState(fresh)
  const [was, setWas] = useState({ ticking, every })
  /** What a pace says, while it runs: one that doesn't says the time from now as something starts reading it. */
  const said = (at: number) => {
    const pace = paceOf(at)
    return pace.timer === undefined ? null : pace.now
  }
  if (was.ticking !== ticking || was.every !== every) {
    setWas({ ticking, every })
    // Stopping, or reading another pace, it keeps what the one it read says now, which it is still reading.
    if (was.ticking) setHeld(later(said(was.every), held))
  }
  const subscribe = useCallback((listener: () => void) => (ticking ? listen(every, listener) : idle()), [ticking, every])
  return useSyncExternalStore(subscribe, () => (ticking ? later(said(every), held) : held))
}
