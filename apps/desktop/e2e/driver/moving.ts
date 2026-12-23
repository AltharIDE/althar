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
