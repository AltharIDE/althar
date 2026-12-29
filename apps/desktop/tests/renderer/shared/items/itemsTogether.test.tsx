import { act, renderHook, waitFor } from '@testing-library/react'
import type { ReactNode } from 'react'
import { describe, expect, it, vi } from 'vitest'

import type { ThreadSnapshot } from '@althar/contracts'

import { keys } from '../../../../src/renderer/data/reads'
import { ServicesProvider } from '../../../../src/renderer/data/Services'
import { useTask } from '../../../../src/renderer/features/task/useTask'
import { changed, fakeClient, items, snapshot } from '../../../fixtures'
import { servicesFor } from '../../../render'

/*
 * A burst of changes to a task's thread, as an agent at work makes them:
 * what it touched is read in one call, and shows in one write, however many
 * items it was. It used to be a call and a write for each; the window's store
 * reads what they moved of the thread's items at once.
 */

describe('what a burst of changes touched in a thread', () => {
  it('is read in one call, and shows in one write', async () => {
    const held = [
      { ...items.says('One'), id: 'i1' },
      { ...items.says('Two'), id: 'i2' },
      { ...items.says('Kept for Althar'), id: 'k1' },
    ]
    const fake = fakeClient({ getThread: vi.fn(async () => snapshot({ items: held })) })
    const services = servicesFor(fake.client)
    const wrapper = ({ children }: { children: ReactNode }) => <ServicesProvider value={services}>{children}</ServicesProvider>
    const { result } = renderHook(() => useTask('th1'), { wrapper })
    await waitFor(() => expect(result.current.snapshot?.items.map((item) => item.id)).toEqual(['i1', 'i2', 'k1']))
    const writes: Array<ReadonlyArray<string>> = []
    services.cache.getQueryCache().subscribe((event) => {
      if (event.type === 'updated' && event.query.queryHash === JSON.stringify(keys.thread('th1')) && event.action.type === 'success')
        writes.push(((event.query.state.data as ThreadSnapshot | undefined)?.items ?? []).map((item) => item.id))
    })
    // The workspace has them as they are now: two changed, one more, and the one kept for Althar gone from what it shows.
    const now = ['i1', 'i2', 'i3'].map((id) => ({ ...items.says(`Read again: ${id}`), id }))
    vi.mocked(fake.client.getThread).mockImplementation(async () => snapshot({ items: now }))
    const whole = () => vi.mocked(fake.client.getThread).mock.calls.filter(([ask]) => ask.limit === undefined).length
    const before = whole()
    act(() => {
      for (const id of ['i1', 'i2', 'i3', 'k1', 'i2']) fake.emit(changed('thread_item', id))
    })
    await waitFor(() => expect(result.current.snapshot?.items.map((item) => item.id)).toEqual(['i1', 'i2', 'i3']))
    expect(whole()).toBe(before + 1)
    expect(fake.client.getThreadItem).not.toHaveBeenCalled()
    expect(writes).toEqual([['i1', 'i2', 'i3']])
    expect(result.current.snapshot?.items.find((item) => item.id === 'i2')?.content).toMatchObject({ text: 'Read again: i2' })
  })
})
