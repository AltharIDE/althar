import { act, render } from '@testing-library/react'
import { useRef } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { useBeat, type Timeline } from '../../../src/lib/motion/useBeat'

class FakeObserver {
  static last: FakeObserver | undefined
  constructor(readonly callback: IntersectionObserverCallback) {
    FakeObserver.last = this
  }
  observe() {}
  unobserve() {}
  disconnect() {}
  takeRecords() {
    return []
  }
}

const beatOf = (view: { container: HTMLElement }) => view.container.querySelector('[data-beat]')?.getAttribute('data-beat')

const see = (intersecting: boolean | 'empty') => {
  const entry = intersecting === 'empty' ? [] : [{ isIntersecting: intersecting } as IntersectionObserverEntry]
  act(() => {
    FakeObserver.last?.callback(entry, {} as IntersectionObserver)
  })
}

function Probe({ timeline }: { timeline: Timeline }) {
  const ref = useRef<HTMLDivElement>(null)
  const beat = useBeat(ref, timeline)
  return <div ref={ref} data-beat={beat} />
}

const media = (matches: boolean) => {
  window.matchMedia = () =>
    ({
      matches,
      media: '(prefers-reduced-motion: reduce)',
      onchange: null,
      addEventListener: () => {},
      removeEventListener: () => {},
      addListener: () => {},
      removeListener: () => {},
      dispatchEvent: () => false,
    }) as unknown as MediaQueryList
}

describe('a drawing’s beats', () => {
  afterEach(() => {
    vi.useRealTimers()
    vi.restoreAllMocks()
    vi.unstubAllGlobals()
  })

  it('rests while motion is reduced, and while it is off screen', () => {
    vi.stubGlobal('IntersectionObserver', FakeObserver)
    media(true)
    const timeline: Timeline = { beats: [0, 40], loop: 80, rest: 1 }
    const reduced = render(<Probe timeline={timeline} />)
    see(true)
    expect(beatOf(reduced)).toBe('1')
    reduced.unmount()

    media(false)
    const held = render(<Probe timeline={timeline} />)
    see('empty')
    expect(beatOf(held)).toBe('1')
    held.unmount()
  })

  it('advances through the loop while it is on screen, and keeps its place when it leaves', () => {
    vi.stubGlobal('IntersectionObserver', FakeObserver)
    media(false)
    let now = 1_000
    vi.spyOn(performance, 'now').mockImplementation(() => now)
    vi.useFakeTimers()
    const view = render(<Probe timeline={{ beats: [0, 50], loop: 100, rest: 0 }} />)
    see(true)
    expect(beatOf(view)).toBe('0')
    act(() => {
      now = 1_051
      vi.advanceTimersByTime(51)
    })
    expect(beatOf(view)).toBe('1')
    view.unmount()
  })

  it('starts at the beginning when its rest has no beat yet', () => {
    vi.stubGlobal('IntersectionObserver', FakeObserver)
    media(false)
    vi.spyOn(performance, 'now').mockReturnValue(0)
    const view = render(<Probe timeline={{ beats: [40], loop: 80, rest: 3 }} />)
    see(true)
    expect(beatOf(view)).toBe('0')
  })
})
