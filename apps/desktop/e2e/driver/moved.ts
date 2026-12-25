import type { Page } from '@playwright/test'

/*
 * What moved in a window since it was last asked, for steps.ts to keep beside each thing a spec does: in Electron's page,
 * every animation and transition its document says it plays, read each frame; the native app says its own (`moved`,
 * apps/native/crates/app/src/hooks/moved.rs).
 */

/** One thing that moved: the class it goes by, what of it changed, and when, in ms from when it was last asked. */
export interface Moved {
  readonly what: string
  readonly props: ReadonlyArray<string>
  readonly from: number
  readonly ms: number
  readonly easing?: string
  readonly said?: string
}

/** In the page: reads what plays each frame, until what plays now has ended, or `most` ms, then says it and begins again. */
export const movedInPage = async (page: Page, most: number): Promise<ReadonlyArray<Moved>> =>
  page.evaluate(async (most) => {
    interface Kept {
      what: string
      props: string[]
      from: number
      ms: number
      easing: string
      said: string
    }
    const held = globalThis as unknown as { __moved?: { began: number; seen: Map<Animation, Kept>; before: Set<Animation> } }
    const nameOf = (one: Element) => {
      const part = one.getAttribute('data-part')
      const classes = (one.getAttribute('class') ?? '')
        .split(/\s+/)
        .filter((name) => name !== '')
        .map((name) => name.replace(/_[\w-]{5}$/, ''))
      return part ?? (classes.length > 0 ? classes.join('.') : one.tagName.toLowerCase())
    }
    const look = () => {
      const now = held.__moved
      if (now === undefined) return
      for (const one of document.getAnimations()) {
        if (now.seen.has(one) || now.before.has(one)) continue
        const effect = one.effect as KeyframeEffect | null
        const target = effect?.target
        if (effect === null || target === null || target === undefined) continue
        const timing = effect.getComputedTiming()
        const frames = effect.getKeyframes()
        const props = new Set<string>()
        for (const frame of frames)
          for (const key of Object.keys(frame)) if (!['offset', 'easing', 'composite', 'computedOffset'].includes(key)) props.add(key)
        const easing = one instanceof CSSTransition || frames.length === 0 ? timing.easing : (frames[0]?.easing ?? timing.easing)
        now.seen.set(one, {
          what: nameOf(target) + (effect.pseudoElement ?? ''),
          props: [...props].sort(),
          from: Math.round(performance.now() - now.began - Number(one.currentTime ?? 0) + Number(timing.delay ?? 0)),
          ms: timing.iterations === Infinity ? -1 : Math.round(Number(timing.duration)),
          easing: (easing === 'linear' ? timing.easing : easing) ?? 'linear',
          said: (target.getAttribute('aria-label') ?? target.textContent ?? '').trim().slice(0, 40),
        })
      }
    }
    if (held.__moved === undefined) {
      held.__moved = { began: performance.now(), seen: new Map(), before: new Set() }
      const every = () => {
        look()
        requestAnimationFrame(every)
      }
      requestAnimationFrame(every)
      return []
    }
    const until = performance.now() + most
    const playing = () =>
      document.getAnimations().some((one) => one.playState === 'running' && one.effect?.getComputedTiming().endTime !== Infinity)
    // oxlint-disable-next-line althar/spec-time -- What a press starts begins a few frames on, and nothing says it won't.
    await new Promise((done) => setTimeout(done, 80))
    // oxlint-disable-next-line althar/spec-time -- A look every so often at what plays, until nothing does.
    while (playing() && performance.now() < until) await new Promise((done) => setTimeout(done, 30))
    look()
    const said = [...held.__moved.seen.values()]
    // What still plays was said: it is not said again.
    held.__moved = { began: performance.now(), seen: new Map(), before: new Set(document.getAnimations()) }
    return said
  }, most)
