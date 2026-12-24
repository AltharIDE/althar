import { act, fireEvent, render, screen } from '@testing-library/react'
import { useRef } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { Pixels } from '../../../src/coordinator/Issue/Pixels'
import { useStickToBottom } from '../../../src/lib/dom/stick'
import { registerVirtualThread } from '../../../src/lib/dom/virtual'

/* A 2D context that records what it is asked to fill. */
function fakeContext() {
  const ctx = { clearRect: vi.fn(), fillRect: vi.fn(), setTransform: vi.fn(), fillStyle: '' }
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(ctx as unknown as CanvasRenderingContext2D)
  vi.spyOn(HTMLCanvasElement.prototype, 'getBoundingClientRect').mockReturnValue({ width: 70, height: 21 } as DOMRect)
  return ctx
}

/* Observers the test can fire. */
function observers() {
  const resize: (() => void)[] = []
  const seen: ((e: { isIntersecting: boolean }[]) => void)[] = []
  vi.stubGlobal(
    'ResizeObserver',
    class {
      constructor(cb: () => void) {
        resize.push(cb)
      }
      observe() {}
      disconnect() {}
    },
  )
  vi.stubGlobal(
    'IntersectionObserver',
    class {
      constructor(cb: (e: { isIntersecting: boolean }[]) => void) {
        seen.push(cb)
      }
      observe() {}
      disconnect() {}
    },
  )
  return { resize: () => resize.forEach((f) => f()), see: (on: boolean) => seen.forEach((f) => f([{ isIntersecting: on }])) }
}

const motion = (reduce: boolean) => vi.spyOn(window, 'matchMedia').mockReturnValue({ matches: reduce } as MediaQueryList)

beforeEach(() => vi.useFakeTimers())
afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

describe('Pixels', () => {
  it('draws one still frame for reduced motion', () => {
    const ctx = fakeContext()
    motion(true)
    render(<Pixels />)
    expect(ctx.clearRect).toHaveBeenCalledTimes(1)
    expect(ctx.fillRect).toHaveBeenCalled()
  })

  it('draws its still frame again in another theme, and only then', async () => {
    const ctx = fakeContext()
    motion(true)
    render(<Pixels />)
    expect(ctx.clearRect).toHaveBeenCalledTimes(1)
    try {
      await act(async () => void (document.documentElement.dataset.theme = 'dark'))
      expect(ctx.clearRect).toHaveBeenCalledTimes(2)
      await act(async () => void (document.documentElement.dataset.theme = 'dark'))
      expect(ctx.clearRect).toHaveBeenCalledTimes(2)
    } finally {
      delete document.documentElement.dataset.theme
    }
  })

  it('draws one still frame where there are no observers', () => {
    const ctx = fakeContext()
    motion(false)
    vi.stubGlobal('IntersectionObserver', undefined)
    render(<Pixels />)
    expect(ctx.clearRect).toHaveBeenCalledTimes(1)
  })

  it('holds a still frame until it plays, then animates at its frame rate while on screen', () => {
    const ctx = fakeContext()
    motion(false)
    const o = observers()
    let frame: FrameRequestCallback = () => {}
    vi.stubGlobal('requestAnimationFrame', (f: FrameRequestCallback) => ((frame = f), 1))
    vi.stubGlobal('cancelAnimationFrame', vi.fn())
    const { rerender, unmount } = render(<Pixels fps={10} />)
    expect(ctx.clearRect).toHaveBeenCalledTimes(1)
    frame(500)
    expect(ctx.clearRect).toHaveBeenCalledTimes(1)
    rerender(<Pixels fps={10} playing />)
    frame(600)
    frame(620)
    expect(ctx.clearRect).toHaveBeenCalledTimes(2)
    o.see(false)
    frame(1000)
    expect(ctx.clearRect).toHaveBeenCalledTimes(2)
    o.see(true)
    o.resize()
    expect(ctx.clearRect).toHaveBeenCalledTimes(3)
    frame(2000)
    expect(ctx.clearRect).toHaveBeenCalledTimes(4)
    unmount()
    expect(cancelAnimationFrame).toHaveBeenCalled()
  })

  it('draws nothing without a context', () => {
    render(<Pixels />)
    expect(document.querySelector('canvas')).toHaveAttribute('aria-hidden', 'true')
  })
})

describe('useStickToBottom', () => {
  function Scroller({ slack }: { slack?: number }) {
    const ref = useRef<HTMLDivElement>(null)
    useStickToBottom(ref, slack)
    return (
      <div ref={ref} data-testid="scroller">
        <div />
      </div>
    )
  }
  const metrics = (el: HTMLElement, scrollHeight: number, clientHeight: number) => {
    Object.defineProperty(el, 'scrollHeight', { value: scrollHeight, configurable: true })
    Object.defineProperty(el, 'clientHeight', { value: clientHeight, configurable: true })
  }

  it('follows growth while at the bottom, and not after you scroll away', () => {
    const o = observers()
    render(<Scroller />)
    const el = screen.getByTestId('scroller')
    metrics(el, 1000, 400)
    o.resize()
    expect(el.scrollTop).toBe(1000)
    el.scrollTop = 100
    fireEvent.scroll(el)
    metrics(el, 1400, 400)
    o.resize()
    expect(el.scrollTop).toBe(100)
  })

  it('stays at the bottom when the browser moves it down, or reports a scroll after more arrived', () => {
    const o = observers()
    render(<Scroller />)
    const el = screen.getByTestId('scroller')
    metrics(el, 1000, 400)
    o.resize()
    // A fold above closes and the browser holds its place, then a card arrives below as it moves back down.
    metrics(el, 900, 400)
    el.scrollTop = 500
    fireEvent.scroll(el)
    metrics(el, 1200, 400)
    el.scrollTop = 600
    fireEvent.scroll(el)
    o.resize()
    expect(el.scrollTop).toBe(1200)
    // Where it followed to, reported once more has come.
    metrics(el, 1800, 400)
    fireEvent.scroll(el)
    o.resize()
    expect(el.scrollTop).toBe(1800)
  })

  it('stays at the bottom as its own room shrinks, as a composer under it grows', () => {
    const watched = new Map<Element, () => void>()
    vi.stubGlobal(
      'ResizeObserver',
      class {
        constructor(private readonly heard: () => void) {}
        observe(el: Element) {
          watched.set(el, this.heard)
        }
        disconnect() {
          watched.clear()
        }
      },
    )
    render(<Scroller />)
    const el = screen.getByTestId('scroller')
    metrics(el, 1000, 400)
    el.scrollTop = 600
    fireEvent.scroll(el)
    // Nothing in it changed size: only the scroller did.
    metrics(el, 1000, 250)
    watched.get(el)?.()
    expect(el.scrollTop).toBe(1000)
    // Read further up, it stays where it is.
    el.scrollTop = 200
    fireEvent.scroll(el)
    metrics(el, 1000, 100)
    watched.get(el)?.()
    expect(el.scrollTop).toBe(200)
  })

  it('stays at the bottom when the browser moves it up to an end that has gone again as it says so', () => {
    const o = observers()
    render(<Scroller />)
    const el = screen.getByTestId('scroller')
    metrics(el, 1000, 400)
    el.scrollTop = 600
    fireEvent.scroll(el)
    // Its contents 2px shorter, moved up as much; then a draft under it takes 178px, before that is heard.
    metrics(el, 998, 222)
    el.scrollTop = 598
    fireEvent.scroll(el)
    expect(el.scrollTop).toBe(998)
    // The draft sent and another typed: the room there was before, for a moment.
    el.scrollTop = 776
    fireEvent.scroll(el)
    el.scrollTop = 598
    fireEvent.scroll(el)
    expect(el.scrollTop).toBe(998)
    // A reader's own scroll stands.
    el.scrollTop = 776
    fireEvent.scroll(el)
    el.scrollTop = 560
    fireEvent.scroll(el)
    o.resize()
    expect(el.scrollTop).toBe(560)
  })

  it('lets the reader go to the very top of what fitted the room until just now', () => {
    const o = observers()
    render(<Scroller />)
    const el = screen.getByTestId('scroller')
    metrics(el, 400, 400)
    fireEvent.scroll(el)
    metrics(el, 1200, 400)
    el.scrollTop = 500
    fireEvent.scroll(el)
    metrics(el, 1200, 1200)
    fireEvent.scroll(el)
    metrics(el, 1200, 400)
    el.scrollTop = 0
    fireEvent.scroll(el)
    o.resize()
    expect(el.scrollTop).toBe(0)
  })

  it('does nothing without a ResizeObserver', () => {
    vi.stubGlobal('ResizeObserver', undefined)
    render(<Scroller />)
    expect(screen.getByTestId('scroller').scrollTop).toBe(0)
  })

  it('lets a virtual thread preserve its distance to the bottom when the column grows', () => {
    const o = observers()
    render(<Scroller />)
    const el = screen.getByTestId('scroller')
    const followResize = vi.fn(() => {
      el.scrollTop = el.scrollHeight - el.clientHeight - 72
    })
    const unregister = registerVirtualThread(el, {
      stops: () => [],
      topOf: () => null,
      bring: () => {},
      bringItem: () => false,
      followResize,
      subscribe: () => () => {},
    })
    try {
      metrics(el, 1000, 400)
      o.resize()
      expect(followResize).toHaveBeenCalledOnce()
      expect(el.scrollTop).toBe(528)
    } finally {
      unregister()
    }
    o.resize()
    expect(el.scrollTop).toBe(1000)
  })
})
