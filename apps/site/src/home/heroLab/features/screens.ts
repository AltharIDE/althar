import sizes from '../../bodies/desktop/screens/sizes.json'

/*
 * PROTOTYPE (heroLab): the app's real screens, from the brand pack (as the
 * story's gallery has them, bodies/desktop/screens): each whole window, at
 * its size and twice it, and the size it was laid out at.
 */

const ONE = import.meta.glob<string>('../../bodies/desktop/screens/*-whole-1x.webp', { eager: true, query: '?url', import: 'default' })
const TWO = import.meta.glob<string>('../../bodies/desktop/screens/*-whole-2x.webp', { eager: true, query: '?url', import: 'default' })

export type ShotId = keyof typeof sizes

export interface Shot {
  /** At the size the window was laid out at, and at twice it, for a closer look. */
  one: string
  two: string
  /** The window's size as laid out, in CSS pixels. */
  width: number
  height: number
}

export const shot = (id: ShotId): Shot => {
  const [w = 0, h = 0] = sizes[id].whole
  return {
    one: ONE[`../../bodies/desktop/screens/${id}-whole-1x.webp`] ?? '',
    two: TWO[`../../bodies/desktop/screens/${id}-whole-2x.webp`] ?? '',
    width: w / 2,
    height: h / 2,
  }
}

/** A part of a screen, in hundredths of its width and height. */
export interface Region {
  x: number
  y: number
  w: number
  h: number
}
