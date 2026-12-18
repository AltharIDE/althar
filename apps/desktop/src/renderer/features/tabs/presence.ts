import { PRESENCE_LASTS } from '@althar/contracts'

import { canCall, type Client } from '../../data/client'
import type { Feed } from '../../data/feed'
import { type KeptPlace, keptStoreOf } from './kept'

/*
 * Where the person is looking in this window, said to their workspace (`SayPresence`), so the clients of their other
 * devices can hear it on the live lane: the task whose thread is on show, the project, or the home. Said once the
 * screen on show has changed and painted, the latest of a quick run of them alone; again whenever the watch starts
 * listening, as it does after the connection broke, when the workspace has forgotten it; and again well within the time a
 * workspace keeps it (`PRESENCE_LASTS`), so it goes soon after the window does, closed or not. Nothing here shows anyone's
 * presence yet.
 */

/** How often it is said again where it hasn't moved: three times in the time a workspace keeps it. */
const AGAIN = PRESENCE_LASTS / 3

const payloadOf = (place: KeptPlace | undefined) =>
  place?.kind === 'thread' ? { threadId: place.threadId } : place?.kind === 'project' ? { projectId: place.projectId } : {}

/** Says where the person looks from now, as the window's screens change, until the returned function is called. */
export const sayPresence = (client: Client, feed: Pick<Feed, 'rewatched'>): (() => void) => {
  // A workspace from before presence hears none.
  if (!canCall(client, 'SayPresence')) return () => undefined
  const kept = keptStoreOf(client)
  let said: string | null = null
  let due: ReturnType<typeof setTimeout> | undefined
  const say = () => {
    due = undefined
    const { screens, shown } = kept.get()
    // Between one screen and the next, none is on show: the next is said as it shows.
    if (shown === null) return
    said = shown
    // A place gone as it was said (a task removed) is said again with the next screen.
    void client.sayPresence(payloadOf(screens.find((screen) => screen.key === shown)?.place)).catch(() => undefined)
  }
  // After the frame that shows it, and once for a run of screens shown one after another: the one on show then.
  const sayLater = () => {
    due ??= setTimeout(say, 0)
  }
  const stopShowing = kept.subscribe(() => {
    if (kept.get().shown !== said) sayLater()
  })
  const stopRewatching = feed.rewatched(sayLater)
  sayLater()
  const again = setInterval(sayLater, AGAIN)
  return () => {
    stopShowing()
    stopRewatching()
    clearInterval(again)
    clearTimeout(due)
  }
}
