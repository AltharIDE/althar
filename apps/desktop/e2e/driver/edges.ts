import type { App, Loc, Scope } from './app'
import { expect } from './driver'
import { ELECTRON } from './electron'

/* What the welcome's and the terminal's specs read past what a person sees, in either app. */

/**
 * Nothing of the welcome's card is drawn outside it, or outside what holds it: no scene, row or mark hangs past an edge.
 * The web's of every element; the native app's of what its tree says is in the card, across it alone, since the tree says
 * where a part is and not what a list that scrolls down cuts of it.
 */
export const fitsItsCard = async (app: App): Promise<void> => {
  if (app.kind === 'native') {
    const { window } = app
    const card = window
      .getByRole('region')
      .filter({ has: window.getByRole('heading', { level: 1 }) })
      .first()
    const box = await card.boundingBox()
    if (box === null) throw new Error('There is no card')
    const past: Array<string> = []
    for (const role of ['heading', 'button', 'img', 'listitem', 'checkbox', 'switch', 'textbox', 'searchbox'] as const)
      for (const part of await card.getByRole(role).all()) {
        const at = await part.boundingBox()
        if (at !== null && at.width > 0 && (at.x < box.x - 0.5 || at.x + at.width > box.x + box.width + 0.5))
          past.push(`${role} ${(await part.textContent()) ?? ''} ${JSON.stringify({ at, box })}`)
      }
    return expect(past).toEqual([])
  }
  const electron = ELECTRON.get(app)
  if (electron === undefined) throw new Error('Not an Electron app of the driver')
  const { page } = electron
  expect(
    await page.evaluate(() => {
      const card = document.querySelector('h1')?.closest('section')
      if (!card) return ['no card']
      const box = card.getBoundingClientRect()
      const out: string[] = []
      for (const el of Array.from(card.querySelectorAll<HTMLElement>('*'))) {
        const r = el.getBoundingClientRect()
        const style = getComputedStyle(el)
        // Screen-reader-only labels have a 1px layout box but clip all their ink.
        if (r.width === 0 || r.height === 0 || style.visibility === 'hidden' || style.clip === 'rect(0px, 0px, 0px, 0px)') continue
        // What a scroller or the scene's frame clips is inside: only what would show past the card counts.
        const shown = { left: r.left, right: r.right, top: r.top, bottom: r.bottom }
        for (let up = el.parentElement; up && up !== card; up = up.parentElement)
          if (getComputedStyle(up).overflow !== 'visible') {
            const clip = up.getBoundingClientRect()
            shown.left = Math.max(shown.left, clip.left)
            shown.right = Math.min(shown.right, clip.right)
            shown.top = Math.max(shown.top, clip.top)
            shown.bottom = Math.min(shown.bottom, clip.bottom)
          }
        if (shown.right <= shown.left || shown.bottom <= shown.top) continue
        if (shown.left < box.left - 0.5 || shown.right > box.right + 0.5 || shown.top < box.top - 0.5 || shown.bottom > box.bottom + 0.5)
          out.push(
            `${el.tagName.toLowerCase()}.${el.className}: ${el.textContent?.slice(0, 60)} ${JSON.stringify({ shown, box: box.toJSON() })}`,
          )
      }
      return out
    }),
  ).toEqual([])
}

/** What a terminal in `within` has the keys by: the web's hidden field over its canvas, the native app's terminal itself. */
export const terminalKeys = (app: App, within: Scope): Loc =>
  app.kind === 'native' ? within.getByLabel('Terminal', { exact: true }) : within.getByRole('textbox', { name: 'Terminal input' })
