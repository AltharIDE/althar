import { PRESENCE_LASTS } from '@althar/contracts'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { Client } from '../../../../src/renderer/data/client'
import { keptStoreOf } from '../../../../src/renderer/features/tabs/kept'
import { sayPresence } from '../../../../src/renderer/features/tabs/presence'
import { remoteConnection } from '../../../fixtures'

const clientOf = (connection?: Client['connection']) =>
  ({ sayPresence: vi.fn(async () => undefined), ...(connection === undefined ? {} : { connection }) }) as unknown as Client & {
    readonly sayPresence: ReturnType<typeof vi.fn>
  }

/** A feed whose watch the test says began again. */
const feedOf = () => {
  const rewatching = new Set<() => void>()
  return {
    rewatched: (listener: () => void) => {
      rewatching.add(listener)
      return () => void rewatching.delete(listener)
    },
    rewatch: () => rewatching.forEach((listener) => listener()),
  }
}

describe('where the person looks, said to the workspace', () => {
  beforeEach(() => void vi.useFakeTimers())
  afterEach(() => void vi.useRealTimers())

  it('says the place on show once it shows, the last of a quick run alone, and again before the home lets it go', () => {
    const client = clientOf()
    const kept = keptStoreOf(client)
    kept.show({ kind: 'home' })
    const stop = sayPresence(client, feedOf())
    // Not as the screen is shown, in the frame that shows it: after.
    expect(client.sayPresence).not.toHaveBeenCalled()
    vi.advanceTimersByTime(0)
    expect(client.sayPresence.mock.calls).toEqual([[{}]])
    // Through three screens at once: only where it stops.
    kept.hide('home:')
    kept.show({ kind: 'thread', threadId: 'thr_1' })
    kept.hide('thread:thr_1')
    kept.show({ kind: 'thread', threadId: 'thr_2' })
    kept.hide('thread:thr_2')
    kept.show({ kind: 'project', projectId: 'proj_1', search: {} })
    vi.advanceTimersByTime(0)
    expect(client.sayPresence.mock.calls).toEqual([[{}], [{ projectId: 'proj_1' }]])
    vi.advanceTimersByTime(PRESENCE_LASTS / 2)
    expect(client.sayPresence).toHaveBeenCalledTimes(3)
    expect(client.sayPresence).toHaveBeenLastCalledWith({ projectId: 'proj_1' })
    stop()
    vi.advanceTimersByTime(PRESENCE_LASTS)
    expect(client.sayPresence).toHaveBeenCalledTimes(3)
  })

  it('says it again as the watch begins again, the home having forgotten it with the connection', () => {
    const client = clientOf()
    const feed = feedOf()
    keptStoreOf(client).show({ kind: 'thread', threadId: 'thr_1' })
    const stop = sayPresence(client, feed)
    vi.advanceTimersByTime(0)
    feed.rewatch()
    vi.advanceTimersByTime(0)
    expect(client.sayPresence.mock.calls).toEqual([[{ threadId: 'thr_1' }], [{ threadId: 'thr_1' }]])
    stop()
  })

  it('says nothing to a home from before presence', () => {
    const client = clientOf(remoteConnection(['GetConnectionInfo', 'WatchFrom']))
    keptStoreOf(client).show({ kind: 'home' })
    sayPresence(client, feedOf())()
    vi.advanceTimersByTime(PRESENCE_LASTS)
    expect(client.sayPresence).not.toHaveBeenCalled()
  })
})
