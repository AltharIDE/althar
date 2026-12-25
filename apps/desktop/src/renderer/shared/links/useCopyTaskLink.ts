import { taskLinkOf } from '@althar/contracts'

import { usePress } from '../../data/press'

/*
 * Copy link, on a task's menu and its card's: a link that opens Althar on the task (althar://task, main/windows/appLinks.ts).
 * It is a press, so the window says Link copied as it is pressed and the clipboard is written behind it; where the clipboard
 * refuses, it says that instead. The link holds the task's id and its project's, nothing else. The line goes by itself.
 */

/** How long what the press said stays, in ms. */
export const SAID_FOR = 1600

/** What a press said, or nothing. */
export type Heard = 'copied' | 'failed' | null

let now: Heard = null

/** What the last copy said, now. */
export const saidNow = (): Heard => now
let timer: ReturnType<typeof setTimeout> | undefined
const listeners = new Set<() => void>()

const say = (next: Heard) => {
  now = next
  clearTimeout(timer)
  if (next !== null) timer = setTimeout(() => say(null), SAID_FOR)
  for (const listener of listeners) listener()
}

export const heard = (listener: () => void) => {
  listeners.add(listener)
  return () => void listeners.delete(listener)
}

/** The task's link copied, as its menu says: said at once, taken back with a line where the clipboard won't take it. */
export const useCopyTaskLink = () => {
  const press = usePress({ latest: true })
  return (taskId: string, projectId: string) =>
    void press({
      show: () => say('copied'),
      send: () =>
        navigator.clipboard === undefined
          ? Promise.reject(new Error('No clipboard'))
          : navigator.clipboard.writeText(taskLinkOf(taskId, projectId)),
      back: () => say('failed'),
    })
}
