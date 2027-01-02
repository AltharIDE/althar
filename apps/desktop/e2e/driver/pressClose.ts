import { type ElectronApplication, expect, type Page } from '@playwright/test'

/** What main writes as it hears the window's own close asked of it, as each run's proof that the press landed. */
const CLOSE_ASKED = 'althar-e2e: the window asked to close'

/**
 * Presses the window's own close and waits for the window to go, and the app with it, as it is the last window. The
 * button closes the window as the mouse's release lands, so Playwright can hear the page close before it hears back
 * from the release it sent: the click is then refused because its page has closed. A page that closed because the app
 * died is refused in the same words, so the refusal is taken as the close only where main heard the window ask for it,
 * and the app then ended cleanly. Any other refusal fails here, before the wait for a close that never comes.
 */
export const pressClose = async (electronApp: ElectronApplication, page: Page) => {
  const app = electronApp.process()
  // Main tells its stdout as it hears the window's own close, beside the handler that closes the window.
  await electronApp.evaluate(({ ipcMain }, said) => {
    ipcMain.on('althar:window', (_event, action: unknown) => {
      if (action === 'close') process.stdout.write(`${said}\n`)
    })
  }, CLOSE_ASKED)
  let out = ''
  app.stdout?.on('data', (chunk: Buffer) => (out += chunk.toString()))
  const closed = new Promise<void>((resolve) => page.on('close', () => resolve()))
  const exited = new Promise<{ code: number | null; signal: NodeJS.Signals | null }>((resolve) =>
    app.once('exit', (code, signal) => resolve({ code, signal })),
  )
  const refused = await page
    .getByRole('button', { name: 'Close the window' })
    .click({ noWaitAfter: true })
    .then(
      () => null,
      (error: unknown) => error,
    )
  if (refused !== null && !(refused instanceof Error && refused.message.includes('Target page, context or browser has been closed')))
    throw refused
  await closed
  expect(await exited).toEqual({ code: 0, signal: null })
  // What it wrote before it exited is read from its output after.
  await expect.poll(() => out).toContain(CLOSE_ASKED)
}
