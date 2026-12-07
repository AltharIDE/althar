import { act, renderHook } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { useAccountRemoval } from '../../../../src/renderer/features/accounts/useAccountRemoval'

/*
 * An account removed leaves the list at once, with a moment to take it back: only once it passes, or the screen goes, is
 * it removed in the runtime, and another removed meanwhile sends the first on at once.
 */

const main = { accountId: 'acc_main', agentId: 'opencode', name: 'main', at: 0 }
const work = { accountId: 'acc_work', agentId: 'codex', name: 'work', at: 1 }

describe('removing an account', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  it('waits its moment before the runtime removes it, and Undo takes it back with nothing sent', () => {
    const remove = vi.fn(async () => undefined)
    const { result } = renderHook(() => useAccountRemoval(remove, 1000))
    act(() => result.current.remove(main))
    expect(result.current.removing).toEqual(main)
    act(() => void vi.advanceTimersByTime(999))
    expect(remove).not.toHaveBeenCalled()
    act(() => void vi.advanceTimersByTime(1))
    expect(remove).toHaveBeenCalledWith('acc_main')
    expect(result.current.removing).toBeNull()
    // Undone, nothing goes, then or later.
    act(() => result.current.remove(work))
    act(() => result.current.undo())
    expect(result.current.removing).toBeNull()
    act(() => void vi.advanceTimersByTime(5000))
    expect(remove).toHaveBeenCalledTimes(1)
  })

  it('sends the one waiting on at once where another is removed, and as the screen goes', () => {
    const remove = vi.fn(async () => undefined)
    const { result, unmount } = renderHook(() => useAccountRemoval(remove, 1000))
    act(() => result.current.remove(main))
    act(() => result.current.remove(work))
    expect(remove).toHaveBeenCalledWith('acc_main')
    expect(result.current.removing).toEqual(work)
    unmount()
    expect(remove).toHaveBeenLastCalledWith('acc_work')
    expect(remove).toHaveBeenCalledTimes(2)
  })

  it('leaves a removal that fails to the runtime’s own word, never an unhandled rejection', async () => {
    const remove = vi.fn(async () => Promise.reject(new Error('No')))
    const { result } = renderHook(() => useAccountRemoval(remove, 10))
    act(() => result.current.remove(main))
    await act(async () => void vi.advanceTimersByTime(10))
    expect(remove).toHaveBeenCalled()
  })
})
