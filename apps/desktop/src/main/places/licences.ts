import { existsSync } from 'node:fs'
import { join } from 'node:path'

import { app, shell } from 'electron'

import { answer } from '../ipc/ipc'
import type { Logs } from '../diagnostics/logs'

/*
 * The licences of what Althar is made with, which a package carries at its root (scripts/notices.ts): About opens them, in
 * whatever the system reads text with.
 */

const licences = () => join(app.getAppPath(), 'THIRD-PARTY-NOTICES.txt')

/** Whether this app carries them: a build from source has none. */
export const carriesLicences = () => existsSync(licences())

export const answerLicences = (logs: Pick<Logs, 'warn'>) => {
  answer('althar:licences', async () => {
    const failed = await shell.openPath(licences())
    if (failed !== '') logs.warn('Could not open the licences', { failed })
  })
}
