import { execFileSync } from 'node:child_process'

import type { App } from './app'
import { ELECTRON } from './electron'
import { NATIVE } from './native'

/** Ends the runtime and tells the app to end in one, as a system does every program of a session that ends. */
export const endSession = async (app: App) => {
  const { pid } = await NATIVE.get(app)!('runtime')
  const own = Number(execFileSync('ps', ['-o', 'ppid=', '-p', String(pid)], { encoding: 'utf8' }))
  for (const one of [Number(pid), own]) process.kill(one, 'SIGTERM')
}

/** Tells the app to end as a system does, by SIGTERM: the app itself, not its runtime. */
export const tellToEnd = async (app: App) => {
  const electron = ELECTRON.get(app)
  if (electron !== undefined) return void electron.electronApp.process().kill('SIGTERM')
  const { pid } = await NATIVE.get(app)!('runtime')
  process.kill(Number(execFileSync('ps', ['-o', 'ppid=', '-p', String(pid)], { encoding: 'utf8' })), 'SIGTERM')
}
