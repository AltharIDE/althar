import type { App } from './app'
import { appKind } from './driver'
import { ELECTRON } from './electron'
import { NATIVE } from './native'

/** How long the native app is watched, and how many frames it shows in that while something in it moves by itself: what a
 * reading or a clock changes takes one now and then. */
const [WATCHED, FRAMES] = [2000, 14]

/** Whether anything in the window moves by itself, with nothing asked of it. */
export const movesByItself = async (app: App) => {
  if (appKind() === 'electron') {
    const { page } = ELECTRON.get(app)!
    return page.evaluate(() => document.getAnimations().some((one) => one.effect?.getComputedTiming().endTime === Infinity))
  }
  const { shown } = (await NATIVE.get(app)!(`idle ${WATCHED}`)) as unknown as { shown: number }
  return shown >= FRAMES
}

/** Whether the window draws with less motion, as its page's `prefers-reduced-motion` says or the native app does. */
export const drawsWithLessMotion = async (app: App) => {
  if (appKind() === 'electron') return ELECTRON.get(app)!.page.evaluate(() => matchMedia('(prefers-reduced-motion: reduce)').matches)
  return ((await NATIVE.get(app)!('tree')) as unknown as { reducedMotion: boolean }).reducedMotion
}
