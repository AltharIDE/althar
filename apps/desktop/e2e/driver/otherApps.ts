import { spawn, spawnSync } from 'node:child_process'

import type { App, Loc } from './app'
import { ELECTRON } from './electron'
import { NATIVE } from './native'
import { onWayland } from './sway'

/*
 * What a person brings from another app without its clipboard: words dragged in, and on Linux the words selected there, which the
 * middle button pastes.
 */

/** Where a field's words start, of one line. */
const startOf = async (field: Loc) => {
  const box = await field.boundingBox()
  if (box === null) throw new Error('Nothing is there to point at')
  return { x: box.x + 1, y: box.y + box.height / 2 }
}

/** Drags `words` in from another app to where a field's own start, and lets them go there. */
export const dropWords = async (app: App, field: Loc, words: string): Promise<void> => {
  const { x, y } = await startOf(field)
  const ask = NATIVE.get(app)
  if (ask === undefined) throw new Error('Not a native app of the driver')
  await ask(`drag text ${x} ${y} ${JSON.stringify(words)}`)
  await ask(`drop text ${x} ${y}`)
}

/** Presses the middle button where a field's words start. */
export const pressMiddle = async (app: App, field: Loc): Promise<void> => {
  const { x, y } = await startOf(field)
  const electron = ELECTRON.get(app)
  if (electron !== undefined) return electron.page.mouse.click(x, y, { button: 'middle' })
  const ask = NATIVE.get(app)
  if (ask === undefined) throw new Error('Not an app of the driver')
  await ask(`hand move ${x} ${y}`)
  await ask(`hand down ${x} ${y} middle`)
  await ask(`hand up ${x} ${y} middle`)
}

/** The words selected in whichever app selected last, as Linux keeps them, asked of the system by `xclip` or `wl-paste`. */
export const selectedWords = (): string => {
  const [reads, ...given] = onWayland() ? ['wl-paste', '--primary', '--no-newline'] : ['xclip', '-o', '-selection', 'primary']
  const read = spawnSync(reads!, given, { encoding: 'utf8' })
  if (read.error !== undefined) throw read.error
  return read.status === 0 ? read.stdout : ''
}

/** Another app selects `words`; it holds them until the next one does. */
export const selectElsewhere = (words: string): Promise<void> =>
  new Promise((done, fail) => {
    const [keeps, ...given] = onWayland() ? ['wl-copy', '--primary'] : ['xclip', '-i', '-selection', 'primary']
    const holds = spawn(keeps!, given, { stdio: ['pipe', 'ignore', 'ignore'] })
    holds.once('error', fail)
    // It goes on in the background once it holds them.
    holds.once('exit', (code) => (code === 0 ? done() : fail(new Error(`xclip ended with ${code}`))))
    holds.stdin.end(words)
  })

/** The middle button by hand, which scrolls as Windows has it: a native app of another system is asked to first. */
export const middleButton = async (app: App) => {
  const electron = ELECTRON.get(app)
  if (electron !== undefined) {
    const { mouse } = electron.page
    return {
      press: async (x: number, y: number) => {
        await mouse.move(x, y)
        await mouse.down({ button: 'middle' })
      },
      move: (x: number, y: number) => mouse.move(x, y),
      letGo: async (x: number, y: number) => {
        await mouse.move(x, y)
        await mouse.up({ button: 'middle' })
      },
    }
  }
  const ask = NATIVE.get(app)
  if (ask === undefined) throw new Error('Not an app of the driver')
  if (process.platform !== 'win32') await ask('middle scrolls')
  return {
    press: async (x: number, y: number) => {
      await ask(`hand move ${x} ${y}`)
      await ask(`hand down ${x} ${y} middle`)
    },
    move: async (x: number, y: number) => void (await ask(`hand move ${x} ${y}`)),
    letGo: async (x: number, y: number) => void (await ask(`hand up ${x} ${y} middle`)),
  }
}
