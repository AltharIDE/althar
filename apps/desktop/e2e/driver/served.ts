import type { Shot } from '@althar/runtime'

import type { App } from './app'
import { ELECTRON } from './electron'
import { NATIVE } from './native'

/*
 * What the app serves its windows and its agents, read as they read it: a picture at an address of its own, and a
 * screenshot as an agent asks for one, which its main process or its web helper draws off screen.
 */

/** A picture as its address serves it, and as the app decodes it. */
export interface Picture {
  readonly type: string | null
  /** What is served, whole. */
  readonly bytes: Buffer
  readonly width: number
  readonly height: number
  /** The still a moving one is shown by until it is played: a PNG of its first frame. */
  readonly still: Buffer
}

/** Reads the picture at an address (`althar-picture://shot/…`) as the window does, under all that keeps its page from others. */
export const pictureAt = async (app: App, address: string): Promise<Picture> => {
  const ask = NATIVE.get(app)
  const { bytes, still, ...read } = ask === undefined ? await inPage(app, address) : await fromNative(ask, address)
  return { ...read, bytes: Buffer.from(bytes, 'base64'), still: Buffer.from(still, 'base64') }
}

type Said = Omit<Picture, 'bytes' | 'still'> & { readonly bytes: string; readonly still: string }

const fromNative = async (ask: (command: string) => Promise<Record<string, unknown>>, address: string) =>
  (await ask(`served picture ${address}`)).picture as Said

const inPage = (app: App, address: string): Promise<Said> => {
  const found = ELECTRON.get(app)
  if (found === undefined) throw new Error('Not an Electron app of the driver')
  return found.page.evaluate(async (url) => {
    const base64 = async (blob: Blob) => btoa([...new Uint8Array(await blob.arrayBuffer())].map((one) => String.fromCharCode(one)).join(''))
    const response = await fetch(url)
    const type = response.headers.get('content-type')
    const blob = await response.blob()
    const bitmap = await createImageBitmap(blob)
    try {
      const canvas = new OffscreenCanvas(bitmap.width, bitmap.height)
      canvas.getContext('2d')?.drawImage(bitmap, 0, 0)
      const still = await canvas.convertToBlob({ type: 'image/png' })
      return { type, bytes: await base64(blob), width: bitmap.width, height: bitmap.height, still: await base64(still) }
    } finally {
      bitmap.close()
    }
  }, address)
}

/** A screenshot's title and width, or why there is none. */
export type Taken = { readonly title: string; readonly width: number } | { readonly error: string }

/** Takes the screenshot asked for, as the runtime has the app take an agent's. */
export const takeShot = async (app: App, shot: Shot): Promise<Taken> => {
  const ask = NATIVE.get(app)
  if (ask !== undefined) {
    const { taken, refused } = (await ask(`served shot ${JSON.stringify(shot)}`)) as {
      readonly taken?: { readonly title: string; readonly width: number }
      readonly refused?: string
    }
    return taken === undefined ? { error: refused ?? '' } : { title: taken.title, width: taken.width }
  }
  const found = ELECTRON.get(app)
  if (found === undefined) throw new Error('Not an Electron app of the driver')
  return found.electronApp.evaluate(
    (_, asked) =>
      (globalThis as unknown as { takeScreenshot: (shot: Shot) => Promise<{ title: string; width: number }> }).takeScreenshot(asked).then(
        ({ title, width }) => ({ title, width }),
        (error: Error) => ({ error: error.message }),
      ),
    shot,
  )
}

/** Has the app take `port` as one of Althar's own listeners, as the runtime says each it opens. */
export const listensOn = async (app: App, port: number): Promise<void> => {
  const ask = NATIVE.get(app)
  if (ask !== undefined) return void (await ask(`served listener ${String(port)}`))
  const found = ELECTRON.get(app)
  if (found === undefined) throw new Error('Not an Electron app of the driver')
  await found.electronApp.evaluate((_, one) => (globalThis as unknown as { listenAs: (port: number) => void }).listenAs(one), port)
}
