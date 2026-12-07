import { describe, expect, it } from 'vitest'

import type { Client } from '../../../../src/renderer/data/client'
import { keptStoreOf } from '../../../../src/renderer/features/tabs/kept'

const storeOf = () => keptStoreOf({} as Client)
const thread = (threadId: string) => ({ kind: 'thread', threadId }) as const
const keysOf = (store: ReturnType<typeof storeOf>) => store.get().screens.map((screen) => screen.key)

describe('a task’s screen drawn ahead', () => {
  it('comes after those kept, and is kept where it is once shown', () => {
    const store = storeOf()
    store.show({ kind: 'home' })
    store.prepare(thread('th1'))
    expect(store.get().ahead?.key).toBe('thread:th1')
    expect(keysOf(store)).toEqual(['home:'])
    store.hide('home:')
    store.show(thread('th1'))
    expect(keysOf(store)).toEqual(['home:', 'thread:th1'])
    expect(store.get()).toMatchObject({ shown: 'thread:th1', ahead: null })
  })

  it('goes as another place shows, or another is reached for', () => {
    const store = storeOf()
    store.show({ kind: 'home' })
    store.prepare(thread('th1'))
    store.prepare(thread('th2'))
    expect(store.get().ahead?.key).toBe('thread:th2')
    store.hide('home:')
    store.show({ kind: 'project', projectId: 'p1', search: {} })
    expect(store.get().ahead).toBeNull()
    expect(keysOf(store)).toEqual(['home:', 'project:p1'])
  })

  it('isn’t drawn again for a screen kept already, and goes with its project as one kept does', () => {
    const store = storeOf()
    store.show(thread('th1'))
    store.prepare(thread('th1'))
    expect(store.get().ahead).toBeNull()
    store.prepare(thread('th2'))
    store.keepOnly((place) => place.kind !== 'thread' || place.threadId !== 'th2')
    expect(store.get().ahead).toBeNull()
    expect(keysOf(store)).toEqual(['thread:th1'])
  })
})
