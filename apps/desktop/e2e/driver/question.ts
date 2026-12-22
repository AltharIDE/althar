import type { App } from './app'
import { expect } from './driver'
import { ELECTRON } from './electron'

/*
 * A question of the system's, over the window (Electron's `showMessageBox`): Electron's is answered in its place, as no
 * page can press it; the native app's is asked over the window that asks, where a display has no box of its own, and pressed there.
 */

/** The button of the system's next question is `button`, as a person presses it: once it is asked, what it asked. */
export const answering = async (app: App, button: string): Promise<() => Promise<string>> => {
  const electronApp = ELECTRON.get(app)?.electronApp
  if (electronApp === undefined)
    return async () => {
      const window = await app.windowAgain()
      const question = window.getByRole('dialog').filter({ has: window.getByRole('button', { name: button, exact: true }) })
      await question.waitFor()
      const said = (await question.textContent()) ?? ''
      await question.getByRole('button', { name: button, exact: true }).click()
      return said
    }
  type Kept = { question?: string }
  await electronApp.evaluate(({ dialog }, button) => {
    dialog.showMessageBox = (async (_window: unknown, options: { message: string; buttons: ReadonlyArray<string> }) => {
      ;(globalThis as Kept).question = options.message
      return { response: options.buttons.indexOf(button), checkboxChecked: false }
    }) as unknown as typeof dialog.showMessageBox
  }, button)
  return async () => {
    let said: string | undefined
    await expect
      .poll(async () => {
        said = await electronApp.evaluate(() => (globalThis as Kept).question)
        return said !== undefined
      })
      .toBe(true)
    return said ?? ''
  }
}
