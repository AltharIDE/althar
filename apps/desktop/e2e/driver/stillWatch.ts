import type { Page } from '@playwright/test'

import type { App } from './app'
import { expect } from './driver'
import { ELECTRON } from './electron'
import { stillNative } from './hooks'

/*
 * What stillThread.spec.ts hears and reads of the coordinator's thread, frame by frame, from Electron's page, or by the
 * native app itself (hooks.ts).
 */

/**
 * Lets `span` go by on the page's own clock. The span is what the spec watches for, not a guess at how long something
 * takes: nothing is awaited but time itself.
 */
const watchFor = async (page: Page, span: number) => {
  const end = (await page.evaluate(() => performance.now())) + span
  await page.waitForFunction((end) => performance.now() >= end, end)
}

/** Two frames drawn, so what was just styled is laid out and the thread has kept its place. */
const drawn = (page: Page) =>
  page.evaluate(() => new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => done()))))

interface Heard {
  /** Each animation that started in the thread, and on what. */
  readonly animations: string[]
  /** Each time something in view stood elsewhere than a frame before, and by how much. */
  readonly moves: string[]
}

/**
 * From now on, the page keeps a note of every animation started in the coordinator's thread (Web Animations, CSS
 * animations and transitions) and, each frame, of where every block in view stands on screen: one a pixel from where it
 * stood the frame before has moved. What is inside `changing` changes for real, and is left out.
 */
const listen = (page: Page, changing: string) =>
  page.evaluate((changing) => {
    const thread = [...document.querySelectorAll('section[aria-label="Conversation"]')].find((one) => one.checkVisibility())
    if (thread === undefined) throw new Error('No conversation on show')
    let scroller = thread.parentElement
    while (scroller !== null && !/(auto|scroll)/.test(getComputedStyle(scroller).overflowY)) scroller = scroller.parentElement
    if (scroller === null) throw new Error('The conversation scrolls in nothing')
    const view = scroller
    const name = (el: Element) => {
      const block = [...thread.children].find((one) => one.contains(el)) ?? el
      return `${el.tagName.toLowerCase()} in ${block.tagName.toLowerCase()}[${block.getAttribute('aria-label') ?? ''}] “${(block.textContent ?? '').trim().slice(0, 40)}”`
    }
    const counts = (el: Element) => thread.contains(el) && el.closest(changing) === null
    const heard: Heard = { animations: [], moves: [] }
    ;(window as unknown as { heard: Heard }).heard = heard
    const animate = Object.getOwnPropertyDescriptor(Element.prototype, 'animate')?.value as Element['animate']
    Element.prototype.animate = function (this: Element, ...args: Parameters<Element['animate']>) {
      if (counts(this)) heard.animations.push(`${JSON.stringify(args[0]).slice(0, 100)} on ${name(this)}`)
      return animate.apply(this, args)
    }
    for (const kind of ['animationstart', 'transitionstart'] as const)
      document.addEventListener(
        kind,
        (event) => {
          if (!(event.target instanceof Element) || !counts(event.target)) return
          const what = event instanceof AnimationEvent ? event.animationName : (event as TransitionEvent).propertyName
          heard.animations.push(`${kind} ${what} on ${name(event.target)}`)
        },
        true,
      )
    let was = new Map<Element, number>()
    const frame = () => {
      const edge = view.getBoundingClientRect()
      const now = new Map<Element, number>()
      for (const block of thread.children) {
        if (block.closest(changing) !== null || block.querySelector(changing) !== null) continue
        const box = block.getBoundingClientRect()
        if (box.height === 0 || box.bottom <= edge.top || box.top >= edge.bottom) continue
        now.set(block, box.top)
        const before = was.get(block)
        if (before !== undefined && Math.abs(box.top - before) >= 0.5)
          heard.moves.push(`${name(block)} ${Math.round(before)} → ${Math.round(box.top)} at ${Math.round(performance.now())}`)
      }
      was = now
      requestAnimationFrame(frame)
    }
    requestAnimationFrame(frame)
  }, changing)

/** The coordinator's thread, to be watched for moving; `still` is the window's own. */
export const stillWatch = (app: App) => {
  if (app.kind === 'native') return stillNative(app)
  const found = ELECTRON.get(app)
  if (found === undefined) throw new Error('Not an Electron app of the driver')
  const { page, locate } = found
  const card = (slug: string) => page.locator(`article[data-task="${slug}"]`)
  return {
    /** A task's card, by its task's slug. */
    card: (slug: string) => locate(card(slug)),
    /** Brings a card to where it can be read: the page has the whole thread, drawn or not. */
    reveal: async (_slug: string) => {},
    /** A card that grows as its task moves on, as one does when a line comes under its title: here, once it isn't at work. */
    growFinishedCards: async () => {
      await page.addStyleTag({ content: 'article[data-task]:not([class*="running"]) { padding-bottom: 40px !important; }' })
      await drawn(page)
    },
    atWork: (slug: string) => expect(locate(card(slug).and(page.locator('[class*="running"]')))).toHaveCount(1),
    finished: (slug: string) => expect(locate(card(slug).and(page.locator('[class*="running"]')))).toHaveCount(0),
    /** Scrolls the reply's end into the view's, at once. */
    scrollToEnd: (text: string) =>
      page
        .getByRole('article', { name: 'Coordinator' })
        .filter({ hasText: text })
        .last()
        .evaluate((element) => element.scrollIntoView({ block: 'end', behavior: 'instant' })),
    /** Whether a task's card is above what is in view. */
    above: (slug: string) =>
      card(slug).evaluate((one) => {
        let scroller = one.parentElement
        while (scroller !== null && !/(auto|scroll)/.test(getComputedStyle(scroller).overflowY)) scroller = scroller.parentElement
        return scroller !== null && one.getBoundingClientRect().bottom <= scroller.getBoundingClientRect().top
      }),
    listen: (changing: string) => listen(page, `article[data-task="${changing}"]`),
    watchFor: (span: number) => watchFor(page, span),
    heard: () => page.evaluate(() => (window as unknown as { heard: Heard }).heard),
  }
}
