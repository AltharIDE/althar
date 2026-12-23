import { execFileSync } from 'node:child_process'
import { join } from 'node:path'

import type { App } from './app'
import { PROCESS } from './native'

/** What the system tells a screen reader of one thing in the window: only what it says is there. */
export interface Told {
  readonly role: string
  readonly names: ReadonlyArray<string>
  readonly level?: number | null
  readonly expanded?: boolean | null
  readonly opens?: string | null
  readonly current?: string | null
}

const READERS = join(import.meta.dirname, '../readAloud')

/**
 * All that macOS or Windows gives a screen reader of the native app's window, asked of the system by a program of its own
 * (readAloud/mac.swift, windows.ps1): what the app hands the system is another matter (readAloud.ts).
 */
export const systemReads = (app: App): ReadonlyArray<Told> => {
  const running = PROCESS.get(app)
  if (running === undefined) throw new Error('Not a native app of the driver')
  const [program, ...given] =
    process.platform === 'darwin'
      ? ['swift', join(READERS, 'mac.swift')]
      : ['powershell', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', join(READERS, 'windows.ps1')]
  const read = execFileSync(program!, [...given, `${running()}`], { encoding: 'utf8', maxBuffer: 2 ** 26 })
  return read
    .split(/\r?\n/)
    .filter((line) => line.startsWith('{'))
    .map((line) => JSON.parse(line) as Told)
}
