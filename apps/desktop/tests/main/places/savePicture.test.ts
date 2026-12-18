import { mkdtempSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { beforeEach, describe, expect, it, vi } from 'vitest'

import { pictureFileName, savePicture } from '../../../src/main/places/savePicture'

const downloads = mkdtempSync(join(tmpdir(), 'althar-save-picture-'))
const showSaveDialog = vi.fn()
/** Where each write went: the picture's own name never, only aside. */
const writtenTo = vi.hoisted(() => [] as Array<unknown>)

vi.mock('node:fs/promises', async (actual) => {
  const real = await actual<typeof import('node:fs/promises')>()
  return {
    ...real,
    writeFile: (async (to: unknown, ...rest: Array<unknown>) => {
      writtenTo.push(to)
      return (real.writeFile as (...args: Array<unknown>) => Promise<void>)(to, ...rest)
    }) as typeof real.writeFile,
  }
})

vi.mock('electron', () => ({
  app: { getPath: () => downloads },
  BrowserWindow: { fromWebContents: () => null },
  dialog: { showSaveDialog: (...args: Array<unknown>) => showSaveDialog(...args) },
  ipcMain: { handle: () => undefined },
}))

const PNG = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3])
const JPEG = new Uint8Array([0xff, 0xd8, 0xff, 0xe0, 4, 5, 6])
const DIGEST = 'a'.repeat(64)
const ADDRESS = `althar-picture://shot/${DIGEST}`

/** A window's web contents, whose session answers an address with `bytes`, or not at all. */
const window = (bytes: Uint8Array | null) => {
  const fetch = vi.fn(async () => (bytes === null ? new Response(null, { status: 404 }) : new Response(Buffer.from(bytes))))
  return { fetch, contents: { session: { fetch } } as unknown as Electron.WebContents }
}

beforeEach(() => showSaveDialog.mockReset())

describe('pictureFileName', () => {
  it('names the file by the picture, with the extension its bytes say', () => {
    expect(pictureFileName('Checkout after.png', 'image/png')).toBe('Checkout after.png')
    expect(pictureFileName('Checkout after.png', 'image/jpeg')).toBe('Checkout after.jpg')
    expect(pictureFileName('A1 · Board: the first card', 'image/png')).toBe('A1 · Board_ the first card.png')
    expect(pictureFileName('', 'image/webp')).toBe('Picture.webp')
  })
})

describe('savePicture', () => {
  it('saves the full-size original where the person chooses, offering Downloads on its own name', async () => {
    const { contents, fetch } = window(JPEG)
    const path = join(downloads, 'chosen.jpg')
    showSaveDialog.mockResolvedValue({ canceled: false, filePath: path })
    expect(await savePicture(contents, ADDRESS, 'Screenshot 2026-12-07 at 21.40.png')).toEqual({ kind: 'saved' })
    expect(fetch).toHaveBeenCalledWith(ADDRESS)
    expect(showSaveDialog.mock.calls[0]?.[0]).toMatchObject({ defaultPath: join(downloads, 'Screenshot 2026-12-07 at 21.40.jpg') })
    expect(new Uint8Array(readFileSync(path))).toEqual(JPEG)
  })

  it('saves a picture the window holds itself, given as its own bytes, as it is', async () => {
    const { contents, fetch } = window(null)
    const path = join(downloads, 'frame.png')
    showSaveDialog.mockResolvedValue({ canceled: false, filePath: path })
    const frame = `data:image/png;base64,${Buffer.from(PNG).toString('base64')}`
    expect(await savePicture(contents, frame, 'Primary display')).toEqual({ kind: 'saved' })
    expect(fetch).not.toHaveBeenCalled()
    expect(showSaveDialog.mock.calls[0]?.[0]).toMatchObject({ defaultPath: join(downloads, 'Primary display.png') })
    expect(new Uint8Array(readFileSync(path))).toEqual(PNG)
  })

  it('moves the picture in whole: the name chosen never holds part of it, and nothing is left aside', async () => {
    const folder = mkdtempSync(join(tmpdir(), 'althar-save-picture-whole-'))
    const path = join(folder, 'whole.png')
    writeFileSync(path, 'what was there')
    showSaveDialog.mockResolvedValue({ canceled: false, filePath: path })
    writtenTo.length = 0
    expect(await savePicture(window(PNG).contents, ADDRESS, 'Board')).toEqual({ kind: 'saved' })
    expect(writtenTo).toHaveLength(1)
    expect(writtenTo).not.toContain(path)
    expect(new Uint8Array(readFileSync(path))).toEqual(PNG)
    expect(readdirSync(folder)).toEqual(['whole.png'])
  })

  it('writes nothing where the person cancels', async () => {
    showSaveDialog.mockResolvedValue({ canceled: true, filePath: '' })
    expect(await savePicture(window(PNG).contents, ADDRESS, 'Board')).toEqual({ kind: 'cancelled' })
  })

  it('saves only a whole picture by Althar’s own address: never a smaller copy, nor anything else', async () => {
    for (const address of [
      `${ADDRESS}?w=1120`,
      'file:///etc/passwd',
      'https://example.com/a.png',
      'data:text/html;base64,PGgxPg==',
      'data:image/svg+xml;base64,PHN2Zz4=',
      42,
    ]) {
      const { contents, fetch } = window(PNG)
      expect(await savePicture(contents, address, 'Board')).toEqual({ kind: 'failed', why: 'This picture can’t be saved.' })
      expect(fetch).not.toHaveBeenCalled()
    }
    expect(showSaveDialog).not.toHaveBeenCalled()
  })

  it('says so where the picture can’t be had, or isn’t a picture, before asking where it goes', async () => {
    expect(await savePicture(window(null).contents, ADDRESS, 'Board')).toEqual({ kind: 'failed', why: 'Couldn’t find this picture.' })
    expect(await savePicture(window(new Uint8Array([1, 2, 3])).contents, ADDRESS, 'Board')).toEqual({
      kind: 'failed',
      why: 'Couldn’t find this picture.',
    })
    // Bytes that say they're a picture and aren't.
    expect(await savePicture(window(null).contents, 'data:image/png;base64,AQID', 'Board')).toEqual({
      kind: 'failed',
      why: 'Couldn’t find this picture.',
    })
    expect(showSaveDialog).not.toHaveBeenCalled()
  })

  it('says so where it can’t be written there', async () => {
    showSaveDialog.mockResolvedValue({ canceled: false, filePath: join(downloads, 'missing', 'folder', 'a.png') })
    expect(await savePicture(window(PNG).contents, ADDRESS, 'Board')).toEqual({ kind: 'failed', why: 'Couldn’t save it there.' })
  })
})
