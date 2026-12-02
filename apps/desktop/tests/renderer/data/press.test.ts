import { renderHook } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { usePress } from '../../../src/renderer/data/press'

/*
 * The one way a press shows at once: what it shows comes before its call
 * goes, in the order presses were made; what is kept says so, and what fails
 * is taken back, each, or, of presses that change one thing, only the latest.
 */

/** A call that waits until the test answers it. */
const held = () => {
  const answer = Promise.withResolvers<string>()
  return { send: vi.fn(() => answer.promise), answer }
}

describe('a press', () => {
  it('shows before its call goes, and is kept with the answer, by its place among the presses', async () => {
    const press = renderHook(() => usePress()).result.current
    const done: Array<string> = []
    const call = held()
    const going = press({
      show: (at) => done.push(`show ${at}, sent ${call.send.mock.calls.length}`),
      send: call.send,
      kept: (answer, at) => done.push(`kept ${answer} ${at}`),
      back: () => done.push('back'),
    })
    expect(done).toEqual(['show 1, sent 0'])
    expect(call.send).toHaveBeenCalledOnce()
    call.answer.resolve('yes')
    expect(await going).toBe(true)
    expect(done).toEqual(['show 1, sent 0', 'kept yes 1'])
  })

  it('takes back each that fails, an older one after a later was made too, where each is its own', async () => {
    const press = renderHook(() => usePress()).result.current
    const back = vi.fn()
    const [first, second] = [held(), held()]
    const older = press({ show: () => undefined, send: first.send, back })
    const later = press({ show: () => undefined, send: second.send, back })
    second.answer.resolve('kept')
    first.answer.reject(new Error('disk full'))
    expect([await older, await later]).toEqual([false, true])
    expect(back).toHaveBeenCalledExactlyOnceWith(new Error('disk full'), 1)
  })

  it('takes back only the latest that fails, of presses that change one thing', async () => {
    const press = renderHook(() => usePress({ latest: true })).result.current
    const back = vi.fn()
    const kept = vi.fn()
    const [first, second] = [held(), held()]
    const older = press({ show: () => undefined, send: first.send, kept, back })
    const later = press({ show: () => undefined, send: second.send, kept, back })
    first.answer.reject(new Error('older refused'))
    expect(await older).toBe(false)
    expect(back).not.toHaveBeenCalled()
    second.answer.reject(new Error('latest refused'))
    expect(await later).toBe(false)
    expect(back).toHaveBeenCalledExactlyOnceWith(new Error('latest refused'), 2)
    // One kept after a later one was made still says so: what it was is the caller's to weigh.
    const third = held()
    const fourth = held()
    const going = [
      press({ show: () => undefined, send: third.send, kept, back }),
      press({ show: () => undefined, send: fourth.send, kept, back }),
    ]
    fourth.answer.resolve('newer')
    third.answer.resolve('older')
    expect(await Promise.all(going)).toEqual([true, true])
    expect(kept.mock.calls).toEqual([
      ['newer', 4],
      ['older', 3],
    ])
  })

  it('takes back a call that throws as it is made, as one that fails', async () => {
    const press = renderHook(() => usePress()).result.current
    const back = vi.fn()
    const shown = vi.fn()
    const going = press({
      show: shown,
      send: () => {
        throw new Error('no connection')
      },
      back,
    })
    expect(shown).toHaveBeenCalledOnce()
    expect(await going).toBe(false)
    expect(back).toHaveBeenCalledExactlyOnceWith(new Error('no connection'), 1)
  })

  it('numbers the presses of one screen made through two in one order, where they share it', () => {
    let made = 0
    const order = () => ++made
    const { result } = renderHook(() => ({ own: usePress({ order }), its: usePress({ order }) }))
    const at: Array<number> = []
    const show = (one: number) => at.push(one)
    void result.current.own({ show, send: held().send, back: () => undefined })
    void result.current.its({ show, send: held().send, back: () => undefined })
    void result.current.own({ show, send: held().send, back: () => undefined })
    // No two share a place: what each shows, held by it, is held apart.
    expect(at).toEqual([1, 2, 3])
  })

  it('stays the same press across renders, so what holds it needn’t change', () => {
    const { result, rerender } = renderHook(() => usePress({ latest: true }))
    const first = result.current
    rerender()
    expect(result.current).toBe(first)
  })
})
