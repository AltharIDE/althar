/* How times and workspaces are named across screens (shared/words). */

import { formats } from '../../../formats'

const { number } = formats('en-GB')

/** When something happened or will, and how long it took (shared/words/time.ts). */
const time = {
  justNow: 'just now',
  minutesAgo: (minutes: number) => `${number(minutes)}m ago`,
  hoursAgo: (hours: number) => `${number(hours)}h ago`,
  /** A day that isn’t today, with the time on it: Tue 14:05, 3 May 14:05. */
  dayAt: (day: string, at: string) => `${day} ${at}`,
  /** Yesterday, with the time on it, as a line that looks back says it: yesterday 14:05. */
  yesterdayAt: (at: string) => `yesterday ${at}`,
  inMinutes: (minutes: number) => `in ${number(minutes)}m`,
  /** With the minutes left over, where there are any. */
  inHours: (hours: number, minutes: number) => (minutes === 0 ? `in ${number(hours)}h` : `in ${number(hours)}h ${number(minutes)}m`),
  /** With the hours left over, where there are any. */
  inDays: (days: number, hours: number) => (hours === 0 ? `in ${number(days)}d` : `in ${number(days)}d ${number(hours)}h`),
  /* How long something took, or has been going. */
  seconds: (seconds: number) => `${number(seconds)}s`,
  minutes: (minutes: number) => `${number(minutes)}m`,
  minutesSeconds: (minutes: number, seconds: number) => `${number(minutes)}m ${number(seconds)}s`,
  hoursMinutes: (hours: number, minutes: number) => `${number(hours)}h ${number(minutes)}m`,
  daysHours: (days: number, hours: number) => `${number(days)}d ${number(hours)}h`,
}

/** The workspace a window shows, where it has no name of its own yet (shared/words/workspaceName.ts). */
const workspaceName = {
  /** In a sentence. */
  thisWorkspace: 'this workspace',
  /** At the start of one, or alone. */
  thisWorkspaceTitle: 'This workspace',
}

export const naming = { time, workspaceName }
