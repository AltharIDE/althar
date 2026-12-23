import { execFileSync } from 'node:child_process'

import type { App } from './app'
import { ELECTRON } from './electron'
import { NATIVE } from './native'

/** Tells the app to end as a system does, by SIGTERM: the app itself, not its runtime. */
export const tellToEnd = async (app: App) => {
  const electron = ELECTRON.get(app)
  if (electron !== undefined) return void electron.electronApp.process().kill('SIGTERM')
  const { pid } = await NATIVE.get(app)!('runtime')
  process.kill(Number(execFileSync('ps', ['-o', 'ppid=', '-p', String(pid)], { encoding: 'utf8' })), 'SIGTERM')
}
