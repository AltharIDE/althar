import { createHash } from 'node:crypto'

import { act, renderHook, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { Mark } from '@althar/ui/composer'

import { MESSAGE_FILES, MESSAGE_IMAGES } from '@althar/contracts'
import { AttachmentKind } from '@althar/ui/foundations'

import type { Attached } from '../../../../src/main/places/attachments'
import {
  INPUT_LIMIT,
  previewOf,
  readImage,
  remember,
  sentAttachments,
  sentOf,
  type Flatten,
  readMarked,
  type Shrink,
  shrinkInWindow,
  text,
} from '../../../../src/renderer/shared/items/images'
import { draftImages } from '../../../../src/renderer/shared/composer/draftImages'
import { draftHistory, draftOf } from '../../../../src/renderer/shared/composer/drafts'
import { takeMessage } from '../../../../src/renderer/shared/conversation/useComposer'
import { sentWith, takesImages, useAttachments } from '../../../../src/renderer/shared/composer/useAttachments'
import { models } from '../../../fixtures'

const be32 = (n: number) => [(n >>> 24) & 0xff, (n >> 16) & 0xff, (n >> 8) & 0xff, n & 0xff]
/** A PNG's signature and header: enough for its kind and size. */
const png = (width: number, height: number, padding = 0) =>
  new Uint8Array([
    0x89,
    0x50,
    0x4e,
    0x47,
    0x0d,
    0x0a,
    0x1a,
    0x0a,
    ...be32(13),
    // IHDR
    0x49,
    0x48,
    0x44,
    0x52,
    ...be32(width),
    ...be32(height),
    8,
    6,
    0,
    0,
    0,
    ...Array.from({ length: padding }, () => 0),
  ])
const fileOf = (bytes: Uint8Array, name: string, type = 'image/png') => new File([new Uint8Array(bytes)], name, { type })
const digest = (bytes: Uint8Array) => createHash('sha256').update(bytes).digest('hex')
const asIs: Shrink = () => Promise.resolve(null)

/* Where IndexedDB would keep the draft's images: nowhere, and what a test says a restart finds. */
const kept = new Map<string, unknown>()
vi.mock('../../../../src/renderer/shared/composer/draftImages', () => ({
  // What a test said a draft's key finds (`keptFor`), and none otherwise: its own, whatever order the others run in.
  draftImages: { read: vi.fn(async (key: string) => (await kept.get(key)) ?? []), write: vi.fn(async () => undefined) },
}))
/** A host with no file behind anything added: as a picture made in the window, or pasted. */
const noFiles = { attach: async () => null, attachPasted: async () => [] }

describe('reading an image to send', () => {
  it('believes its bytes, and keeps them, their digest and size, to send and to draw', async () => {
    const bytes = png(640, 400)
    const shrink = vi.fn(asIs)
    const read = await readImage(fileOf(bytes, 'shot.png', 'application/octet-stream'), shrink)
    expect(read).toEqual({
      ok: true,
      image: {
        name: 'shot.png',
        mediaType: 'image/png',
        data: Buffer.from(bytes).toString('base64'),
        digest: digest(bytes),
        bytes: bytes.length,
        width: 640,
        height: 400,
        src: `data:image/png;base64,${Buffer.from(bytes).toString('base64')}`,
      },
    })
    expect(shrink).not.toHaveBeenCalled()
  })

  it('refuses what isn’t a PNG, JPEG, GIF or WebP, whatever it is called, and names one pasted with no name', async () => {
    const svg = new TextEncoder().encode('<svg xmlns="http://www.w3.org/2000/svg"/>')
    expect(await readImage(fileOf(svg, 'logo.png'), asIs)).toEqual({ ok: false, note: text.unsupported('logo.png') })
    expect(await readImage(fileOf(svg, ''), asIs)).toEqual({ ok: false, note: text.unsupported('Pasted image') })
  })

  it('draws a large one smaller first, and sends what it drew', async () => {
    const smaller = png(2000, 1500)
    const shrink = vi.fn<Shrink>(() => Promise.resolve({ bytes: smaller, type: 'image/png' }))
    const read = await readImage(fileOf(png(4000, 3000), 'wide.png'), shrink)
    expect(shrink).toHaveBeenCalledWith(expect.any(Uint8Array), 'image/png', MESSAGE_IMAGES.edge)
    expect(read.ok && [read.image.width, read.image.height, read.image.digest]).toEqual([2000, 1500, digest(smaller)])
  })

  it('sends one it can’t draw as it is, unless it is too many bytes, and refuses one too large to read', async () => {
    const wide = png(4000, 3000)
    expect((await readImage(fileOf(wide, 'wide.png'), asIs)).ok).toBe(true)
    expect((await readImage(fileOf(wide, 'wide.png'), () => Promise.reject(new Error('no canvas')))).ok).toBe(true)
    const heavy = png(100, 100, MESSAGE_IMAGES.bytes)
    expect(await readImage(fileOf(heavy, 'heavy.png'), asIs)).toEqual({ ok: false, note: text.tooLarge('heavy.png') })
    const huge = fileOf(png(10, 10), 'huge.png')
    Object.defineProperty(huge, 'size', { value: INPUT_LIMIT + 1 })
    const shrink = vi.fn(asIs)
    expect(await readImage(huge, shrink)).toEqual({ ok: false, note: text.tooLarge('huge.png') })
    expect(shrink).not.toHaveBeenCalled()
  })

  it('says when it couldn’t read a file', async () => {
    const gone = fileOf(png(10, 10), 'gone.png')
    Object.defineProperty(gone, 'arrayBuffer', { value: () => Promise.reject(new Error('moved')) })
    expect(await readImage(gone, asIs)).toEqual({ ok: false, note: text.unreadable('gone.png') })
  })
})

describe('drawing an image smaller in the window', () => {
  afterEach(() => vi.unstubAllGlobals())

  /** The window's canvas, as far as drawing smaller uses it: each draw's size and kind, and the bytes it gives back. */
  const canvas = (bitmap: { width: number; height: number }, sizes: Partial<Record<string, number>> = {}, context = true) => {
    const drawn: Array<{ width: number; height: number; type: string; filled: boolean }> = []
    const close = vi.fn()
    vi.stubGlobal('createImageBitmap', () => Promise.resolve({ ...bitmap, close }))
    vi.stubGlobal(
      'OffscreenCanvas',
      class {
        filled = false
        constructor(
          readonly width: number,
          readonly height: number,
        ) {}
        getContext() {
          if (!context) return null
          return {
            fillStyle: '',
            fillRect: () => {
              this.filled = true
            },
            drawImage: () => undefined,
          }
        }
        convertToBlob({ type }: { type: string }) {
          drawn.push({ width: this.width, height: this.height, type, filled: this.filled })
          return Promise.resolve(new Blob([new Uint8Array(sizes[type] ?? 10)], { type }))
        }
      },
    )
    return { drawn, close }
  }

  it('draws a PNG as a PNG, at most the edge on its long side, and lets the picture go', async () => {
    const { drawn, close } = canvas({ width: 4000, height: 1000 })
    const smaller = await shrinkInWindow(png(4000, 1000), 'image/png', 2000)
    expect(smaller?.type).toBe('image/png')
    expect(drawn).toEqual([{ width: 2000, height: 500, type: 'image/png', filled: false }])
    expect(close).toHaveBeenCalled()
  })

  it('draws a JPEG, or a PNG still too many bytes, as a JPEG on white', async () => {
    const { drawn } = canvas({ width: 3000, height: 3000 }, { 'image/png': MESSAGE_IMAGES.bytes + 1 })
    expect((await shrinkInWindow(new Uint8Array([0xff, 0xd8, 0xff]), 'image/jpeg', 2000))?.type).toBe('image/jpeg')
    expect(drawn.splice(0).map((draw) => [draw.type, draw.filled])).toEqual([['image/jpeg', true]])
    const smaller = await shrinkInWindow(png(3000, 3000), 'image/png', 2000)
    expect(smaller?.type).toBe('image/jpeg')
    expect(drawn.map((draw) => [draw.type, draw.filled])).toEqual([
      ['image/png', false],
      ['image/jpeg', true],
    ])
  })

  it('draws nothing where the window gives it no canvas to draw on', async () => {
    canvas({ width: 10, height: 10 }, {}, false)
    expect(await shrinkInWindow(png(10, 10), 'image/gif', 2000)).toBeNull()
  })
})

describe('images in the thread', () => {
  it('draws what this window sent from its own bytes, the newest few, and the rest from the store', () => {
    remember('a'.repeat(64), 'data:image/png;base64,AAAA')
    expect(previewOf('a'.repeat(64))).toBe('data:image/png;base64,AAAA')
    for (let n = 0; n < 40; n += 1) remember(n.toString(16).padStart(64, '0'), 'data:,')
    expect(previewOf('a'.repeat(64))).toBeUndefined()
    remember('0'.repeat(64), 'data:image/png;base64,BBBB')
    const [own, kept, unkept] = sentAttachments([
      { digest: '0'.repeat(64), mediaType: 'image/png', bytes: 2048, width: 640, height: 400, name: 'shot.png', unkept: null },
      { digest: 'b'.repeat(64), mediaType: 'image/jpeg', bytes: 300, width: null, height: null, name: null, unkept: null },
      { digest: null, mediaType: 'image/png', bytes: 0, width: null, height: null, name: null, unkept: 'unkept' },
    ])
    expect(own).toEqual({
      id: `${'0'.repeat(64)}:0`,
      kind: AttachmentKind.Image,
      name: 'shot.png',
      meta: '640 × 400 · 2 KB',
      src: 'data:image/png;base64,BBBB',
      thumb: 'data:image/png;base64,BBBB',
      // Saved from the store, whatever the window drew it from.
      original: `althar-picture://shot/${'0'.repeat(64)}`,
      width: 640,
      height: 400,
    })
    expect(kept).toMatchObject({ name: 'Image 2', src: `althar-picture://shot/${'b'.repeat(64)}`, meta: '300 B' })
    expect(kept && 'thumb' in kept && kept.thumb).toBe(`althar-picture://shot/${'b'.repeat(64)}?w=1120`)
    expect(unkept).toMatchObject({ name: 'Image 3', status: 'failed' })
  })

  it('sends an image by its bytes, or by its digest where the store keeps it', () => {
    expect(sentOf({ data: 'AAAA', digest: 'c'.repeat(64), name: 'a.png' })).toEqual({ data: 'AAAA', name: 'a.png' })
    expect(sentOf({ data: null, digest: 'c'.repeat(64), name: 'a.png' })).toEqual({ digest: 'c'.repeat(64), name: 'a.png' })
    expect(sentWith(undefined)).toEqual({})
    expect(sentWith({ sent: [], pictures: [], files: [], attached: [] })).toEqual({})
  })

  it('knows which agents take images, from their models', () => {
    expect([takesImages(models, 'claude-code'), takesImages(models, 'codex'), takesImages(models, 'opencode')]).toEqual([true, false, null])
    expect([takesImages(null, 'codex'), takesImages(models, null)]).toEqual([null, null])
  })
})

describe('the images waiting in a composer', () => {
  const claude = { name: 'Claude Code', takes: true }
  // What a draft kept is read when its composer first shows it, and nothing goes before: read first, whatever order these run in.
  beforeEach(async () => {
    for (const key of ['thread:th1', 'thread:undo', 'thread:reading', 'thread:failing', 'thread:lost']) {
      const mounted = renderHook(() => useAttachments(key, noFiles, asIs))
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 0))
      })
      mounted.unmount()
    }
  })
  /** Words Undo would put back: none in these drafts. */
  const put = () => undefined
  const codex = { name: 'Codex', takes: false }

  it('reads what is added, shows it, and sends it with the message, drawn from its own bytes', async () => {
    const { result } = renderHook(() => useAttachments('thread:th1', noFiles, asIs))
    const bytes = png(640, 400)
    act(() => result.current.props(claude).onAddFiles([fileOf(bytes, 'shot.png')]))
    expect(result.current.props(claude).images).toEqual([{ id: 'image-1', name: 'shot.png', reading: true }])
    await waitFor(() => expect(result.current.props(claude).images[0]?.src).toMatch(/^data:image\/png;base64,/))
    let outgoing = null as ReturnType<typeof result.current.take>
    act(() => {
      outgoing = result.current.take(claude)
    })
    expect(outgoing?.sent).toEqual([{ data: Buffer.from(bytes).toString('base64'), name: 'shot.png' }])
    expect(outgoing?.pictures).toEqual([
      { digest: digest(bytes), mediaType: 'image/png', bytes: bytes.length, width: 640, height: 400, name: 'shot.png', unkept: null },
    ])
    expect(previewOf(digest(bytes))).toMatch(/^data:image\/png/)
    act(() => result.current.clear())
    expect(result.current.props(claude).images).toEqual([])
  })

  it('says why it refused one, takes one off, and takes no more than a message carries', async () => {
    const { result } = renderHook(() => useAttachments('thread:th1', noFiles, asIs))
    const svg = new TextEncoder().encode('<svg/>')
    act(() => result.current.props(claude).onAddFiles([fileOf(svg, 'logo.svg'), fileOf(png(1, 1), 'a.png')]))
    await waitFor(() => expect(result.current.props(claude).fileNote).toBe(text.unsupported('logo.svg')))
    await waitFor(() => expect(result.current.props(claude).images.map((image) => image.name)).toEqual(['a.png']))
    act(() => result.current.props(claude).onRemoveImage('image-2'))
    expect(result.current.props(claude)).toMatchObject({ images: [] })
    expect(result.current.props(claude).fileNote).toBeUndefined()
    const many = Array.from({ length: MESSAGE_IMAGES.count + 2 }, (_, n) => fileOf(png(1, 1), `${n}.png`))
    act(() => result.current.props(claude).onAddFiles(many))
    expect(result.current.props(claude).images).toHaveLength(MESSAGE_IMAGES.count)
    expect(result.current.props(claude).fileNote).toBe(text.tooMany)
  })

  it('puts back an image and a file taken off where they were, as they were, with Undo, and takes them off again with Redo', async () => {
    const attached = (name: string): Attached => ({ ok: true, grant: `grant-${name}`, name, kind: 'file', bytes: 10, entries: null })
    const host = { attach: async (file: File) => attached(file.name), attachPasted: async () => [] }
    const { result } = renderHook(() => useAttachments('thread:undo', host, asIs))
    act(() =>
      result.current
        .props(claude)
        .onAddFiles([fileOf(png(1, 1), 'a.png'), fileOf(png(2, 2), 'b.png'), fileOf(new Uint8Array([1]), 'notes.txt', 'text/plain')]),
    )
    await waitFor(() => expect(result.current.props(claude).images.every((one) => one.src !== undefined)).toBe(true))
    await waitFor(() => expect(result.current.props(claude).files[0]?.reading).toBeUndefined())
    const before = draftOf('thread:undo').images[0]
    act(() => result.current.props(claude).onRemoveImage('image-1'))
    act(() => result.current.props(claude).onRemoveFile('image-3'))
    expect(result.current.props(claude).images.map((one) => one.name)).toEqual(['b.png'])
    const history = draftHistory('thread:undo')
    act(() => void history.undo(put))
    expect(result.current.props(claude).files.map((one) => one.name)).toEqual(['notes.txt'])
    act(() => void history.undo(put))
    expect(result.current.props(claude).images.map((one) => one.name)).toEqual(['a.png', 'b.png'])
    // The very one that went, its bytes and all.
    expect(draftOf('thread:undo').images[0]).toBe(before)
    act(() => void history.redo(put))
    expect(result.current.props(claude).images.map((one) => one.name)).toEqual(['b.png'])
    // Sent: none of it comes back into the next message.
    act(() => result.current.clear())
    expect(history.undo(put)).toBe(false)
  })

  /** A picture whose bytes come when the test says: `give` them, or `fail` with ones that aren't a picture. */
  const later = (name: string) => {
    let give: (bytes: Uint8Array) => void = () => undefined
    const file = fileOf(png(1, 1), name)
    const bytes = new Promise<Uint8Array>((resolve) => {
      give = resolve
    })
    Object.defineProperty(file, 'arrayBuffer', { value: () => bytes.then((one) => one.buffer) })
    Object.defineProperty(file, 'bytes', { value: () => bytes })
    return { file, give: () => give(png(1, 1)), fail: () => give(new TextEncoder().encode('not a picture')) }
  }

  it('brings back as read an image taken off while it was read, whether Undo comes before its reading ends or after', async () => {
    // Its reading ends once its bytes are hashed, which the window hands off: the test waits for that, not for a while.
    const hashed = vi.spyOn(crypto.subtle, 'digest')
    try {
      const { result } = renderHook(() => useAttachments('thread:reading', noFiles, asIs))
      const first = later('first.png')
      const second = later('second.png')
      act(() => result.current.props(claude).onAddFiles([first.file, second.file]))
      act(() => result.current.props(claude).onRemoveImage('image-1'))
      act(() => result.current.props(claude).onRemoveImage('image-2'))
      expect(result.current.props(claude).images).toEqual([])
      const history = draftHistory('thread:reading')
      // Read while it was away: it comes back read.
      await act(async () => first.give())
      await waitFor(() => expect(hashed).toHaveResolvedTimes(1))
      act(() => void history.undo(put))
      act(() => void history.undo(put))
      expect(result.current.props(claude).images.map((one) => one.name)).toEqual(['first.png', 'second.png'])
      expect(result.current.props(claude).images[0]?.src).toMatch(/^data:image\/png/)
      // Back before its reading ended: it ends in place.
      expect(result.current.props(claude).images[1]?.reading).toBe(true)
      await act(async () => second.give())
      await waitFor(() => expect(result.current.props(claude).images[1]?.src).toMatch(/^data:image\/png/))
    } finally {
      hashed.mockRestore()
    }
  })

  it('brings one back after those before it that are still there, where one before it failed to read since', async () => {
    const { result } = renderHook(() => useAttachments('thread:failing', noFiles, asIs))
    const slow = later('slow.png')
    act(() => result.current.props(claude).onAddFiles([slow.file, fileOf(png(1, 1), 'b.png'), fileOf(png(1, 1), 'c.png')]))
    await waitFor(() => expect(result.current.props(claude).images.filter((one) => one.src !== undefined)).toHaveLength(2))
    act(() => result.current.props(claude).onRemoveImage('image-2'))
    await act(async () => slow.fail())
    await waitFor(() => expect(result.current.props(claude).images.map((one) => one.name)).toEqual(['c.png']))
    act(() => void draftHistory('thread:failing').undo(put))
    expect(result.current.props(claude).images.map((one) => one.name)).toEqual(['b.png', 'c.png'])
  })

  it('has nothing to bring back of one whose reading failed after it was taken off, and goes on to the step before', async () => {
    const { result } = renderHook(() => useAttachments('thread:lost', noFiles, asIs))
    act(() => result.current.props(claude).onAddFiles([fileOf(png(1, 1), 'kept.png')]))
    await waitFor(() => expect(result.current.props(claude).images[0]?.src).toBeDefined())
    const broken = later('broken.png')
    act(() => result.current.props(claude).onAddFiles([broken.file]))
    act(() => result.current.props(claude).onRemoveImage('image-1'))
    act(() => result.current.props(claude).onRemoveImage('image-2'))
    await act(async () => broken.fail())
    act(() => void draftHistory('thread:lost').undo(put))
    expect(result.current.props(claude).images.map((one) => one.name)).toEqual(['kept.png'])
  })

  it('holds the message back while an image is still being read', () => {
    const { result } = renderHook(() => useAttachments('thread:th1', noFiles, asIs))
    const slow = fileOf(png(1, 1), 'slow.png')
    Object.defineProperty(slow, 'arrayBuffer', { value: () => new Promise<ArrayBuffer>(() => undefined) })
    act(() => result.current.props(claude).onAddFiles([slow]))
    let outgoing: ReturnType<typeof result.current.take> | undefined
    act(() => {
      outgoing = result.current.take(claude)
    })
    expect(outgoing).toBeNull()
    expect(result.current.props(claude).fileNote).toBe(text.stillReading)
  })

  it('reads a picture copied in the file manager and pasted as an image, from its own bytes; anything beside it, and it for an agent that takes no images, as a file', async () => {
    const bytes = png(640, 400)
    const copied = [
      {
        ok: true as const,
        grant: 'grant_shot',
        name: 'shot.png',
        kind: 'file' as const,
        bytes: bytes.length,
        entries: null,
        picture: { type: 'image/png', data: bytes },
      },
      { ok: true as const, grant: 'grant_log', name: 'run.log', kind: 'file' as const, bytes: 12, entries: null },
    ]
    const host = { attach: async () => null, attachPasted: async () => copied }
    const { result } = renderHook(() => useAttachments('thread:th1', host, asIs))
    // The page gets Finder's picture of the files, which isn't what goes.
    act(() => result.current.props(claude).onAddFiles([fileOf(png(16, 16), 'icon.png')], 'paste'))
    await waitFor(() => expect(result.current.props(claude).images[0]?.src).toMatch(/^data:image\/png;base64,/))
    expect(result.current.props(claude).images).toHaveLength(1)
    expect(result.current.props(claude).files).toEqual([{ id: expect.any(String), name: 'run.log', meta: '12 B' }])
    let outgoing = null as ReturnType<typeof result.current.take>
    act(() => {
      outgoing = result.current.take(claude)
    })
    expect(outgoing?.pictures).toMatchObject([{ digest: digest(bytes), width: 640, height: 400, name: 'shot.png' }])
    expect(outgoing?.files).toEqual([{ grant: 'grant_log' }])
    act(() => result.current.clear())
    act(() => result.current.props(codex).onAddFiles([], 'paste'))
    await waitFor(() => expect(result.current.props(codex).files.map((one) => one.name)).toEqual(['shot.png', 'run.log']))
    expect(result.current.props(codex).images).toEqual([])
  })

  it('respects the attachment limits when a pending paste resolves after a drop', async () => {
    const bytes = png(1, 1)
    const clipboard = Promise.withResolvers<Attached[]>()
    const attached = (name: string) => ({ ok: true as const, grant: `grant:${name}`, name, kind: 'file' as const, bytes: 1, entries: null })
    const host = { attach: async (file: File) => attached(file.name), attachPasted: () => clipboard.promise }
    const { result } = renderHook(() => useAttachments('thread:th1', host, asIs))
    act(() => result.current.props(claude).onAddFiles([], 'paste'))
    const images = Array.from({ length: MESSAGE_IMAGES.count }, (_, index) => fileOf(bytes, `${index}.png`))
    const files = Array.from({ length: MESSAGE_FILES.count }, (_, index) => new File([''], `${index}.txt`))
    act(() => result.current.props(claude).onAddFiles([...images, ...files], 'drop'))
    await act(async () => {
      clipboard.resolve([{ ...attached('pasted.png'), picture: { type: 'image/png', data: bytes } }, attached('pasted.txt')])
    })
    expect(result.current.props(claude).images.map((image) => image.name)).toEqual(images.map((file) => file.name))
    expect(result.current.props(claude).files.map((file) => file.name)).toEqual(files.map((file) => file.name))
  })

  it('takes none for an agent that doesn’t take images, and holds back those added before it was picked, saying why', async () => {
    const { result } = renderHook(() => useAttachments('thread:th1', noFiles, asIs))
    // A picture with no file behind it, as a pasted one, can't go to it as a file either.
    act(() => result.current.props(codex).onAddFiles([fileOf(png(1, 1), 'a.png')]))
    await waitFor(() => expect(result.current.props(codex)).toMatchObject({ images: [], files: [], fileNote: text.refused('Codex') }))
    act(() => result.current.props(claude).onAddFiles([fileOf(png(1, 1), 'a.png')]))
    await waitFor(() => expect(result.current.props(claude).images[0]?.src).toBeDefined())
    expect(result.current.props(codex).fileNote).toBe(text.blocked('Codex'))
    let outgoing: ReturnType<typeof result.current.take> | undefined
    act(() => {
      outgoing = result.current.take(codex)
    })
    expect(outgoing).toBeNull()
    // With nothing waiting, a message goes to it as before.
    act(() => result.current.clear())
    act(() => {
      outgoing = result.current.take(codex)
    })
    expect(outgoing).toEqual({ sent: [], pictures: [], files: [], attached: [] })
  })

  it('gives back what went with a message Althar didn’t take, bytes and all, before any added since', async () => {
    const { result } = renderHook(() => useAttachments('thread:th1', noFiles, asIs))
    const bytes = png(640, 400)
    act(() => result.current.props(claude).onAddFiles([fileOf(bytes, 'shot.png')]))
    await waitFor(() => expect(result.current.props(claude).images[0]?.src).toBeDefined())
    act(() =>
      result.current.restore({
        pictures: [{ digest: 'd'.repeat(64), mediaType: 'image/png', bytes: 68, width: 1, height: 1, name: 'kept.png', unkept: null }],
        files: [],
      }),
    )
    let outgoing: ReturnType<typeof result.current.take> = null
    act(() => {
      outgoing = result.current.take(claude)
    })
    act(() => result.current.clear())
    act(() =>
      result.current.restore({
        pictures: [{ digest: 'e'.repeat(64), mediaType: 'image/png', bytes: 68, width: 1, height: 1, name: 'later.png', unkept: null }],
        files: [],
      }),
    )
    const sent = outgoing
    if (sent !== null) act(() => result.current.giveBack(sent))
    expect(result.current.props(claude).images.map((image) => [image.name, image.src?.slice(0, 22)])).toEqual([
      ['shot.png', 'data:image/png;base64,'],
      ['kept.png', 'althar-picture://shot/'],
      ['later.png', 'althar-picture://shot/'],
    ])
    let again: ReturnType<typeof result.current.take> = null
    act(() => {
      again = result.current.take(claude)
    })
    expect(again).toMatchObject({
      sent: [
        { data: Buffer.from(bytes).toString('base64'), name: 'shot.png' },
        { digest: 'd'.repeat(64), name: 'kept.png' },
        { digest: 'e'.repeat(64), name: 'later.png' },
      ],
    })
  })

  it('says a queued message’s images don’t fit beside those waiting, and holds back more than a message carries', () => {
    const { result } = renderHook(() => useAttachments('thread:th1', noFiles, asIs))
    const picture = (n: number) => ({
      digest: n.toString(16).padStart(64, '0'),
      mediaType: 'image/png',
      bytes: 68,
      width: 1,
      height: 1,
      name: `${n}.png`,
      unkept: null,
    })
    const nine = Array.from({ length: 9 }, (_, n) => picture(n))
    act(() => result.current.restore({ pictures: nine, files: [] }))
    let fits = true
    act(() => {
      fits = result.current.fits({ pictures: [picture(9), { ...picture(10), digest: null }], files: [] })
    })
    expect(fits).toBe(true)
    act(() => {
      fits = result.current.fits({ pictures: [picture(9), picture(10)], files: [] })
    })
    expect(fits).toBe(false)
    expect(result.current.props(claude).fileNote).toBe(text.noRoom)
    // Put back anyway, as a send given back beside others: nothing is dropped, and nothing goes until some are taken off.
    act(() => result.current.restore({ pictures: [picture(9), picture(10)], files: [] }))
    let outgoing: ReturnType<typeof result.current.take> | undefined
    act(() => {
      outgoing = result.current.take(claude)
    })
    expect(outgoing).toBeNull()
    expect(result.current.props(claude).images).toHaveLength(11)
    expect(result.current.props(claude).fileNote).toBe(text.tooMany)
  })

  it('puts back the images of a message taken back from the queue, to go again by their digests', () => {
    const { result } = renderHook(() => useAttachments('thread:th1', noFiles, asIs))
    act(() =>
      result.current.restore({
        pictures: [
          { digest: 'd'.repeat(64), mediaType: 'image/png', bytes: 68, width: 1, height: 1, name: 'shot.png', unkept: null },
          { digest: null, mediaType: 'image/png', bytes: 0, width: null, height: null, name: null, unkept: 'unkept' },
          { digest: 'e'.repeat(64), mediaType: 'image/png', bytes: 68, width: 1, height: 1, name: null, unkept: null },
        ],
        files: [],
      }),
    )
    expect(result.current.props(claude).images).toEqual([
      // The window holds none of their bytes, so they can't be marked up.
      { id: 'image-1', name: 'shot.png', src: `althar-picture://shot/${'d'.repeat(64)}?w=1120`, width: 1, height: 1, markable: false },
      { id: 'image-2', name: 'Image 2', src: `althar-picture://shot/${'e'.repeat(64)}?w=1120`, width: 1, height: 1, markable: false },
    ])
    let outgoing: ReturnType<typeof result.current.take> | undefined
    act(() => {
      outgoing = result.current.take(claude)
    })
    expect(outgoing?.sent).toEqual([
      { digest: 'd'.repeat(64), name: 'shot.png' },
      { digest: 'e'.repeat(64), name: 'Image 2' },
    ])
  })
})

describe('marking up an image waiting in a composer', () => {
  const claude = { name: 'Claude Code', takes: true }
  const noFiles = { attach: async () => null, attachPasted: async () => [] }
  const pin = (id: string, note: string): Mark => ({ id, kind: 'pin', x: 0.5, y: 0.5, note })
  const box: Mark = { id: 'box', kind: 'box', x: 0.1, y: 0.1, width: 0.2, height: 0.2 }
  const original = png(640, 400)
  /** A draft of its own for each run of each test, so no run finds what another left kept or loaded. */
  let runs = 0
  const fresh = (name: string) => `thread:${name}:${(runs += 1)}`
  /** What drawing the marks into the pixels comes to: another picture of the same size. */
  const marked = png(640, 400, 9)
  const drawnAs: Flatten = async () => ({ bytes: marked, type: 'image/png' })
  const added = async (key: string, flatten: Flatten = drawnAs) => {
    const hook = renderHook(() => useAttachments(key, noFiles, asIs, flatten))
    act(() => hook.result.current.props(claude).onAddFiles([fileOf(original, 'shot.png')]))
    await waitFor(() => expect(hook.result.current.props(claude).images[0]?.src).toBeDefined())
    const id = hook.result.current.props(claude).images[0]!.id
    return { ...hook, id }
  }

  it('shows the marks over its thumbnail at once, with the picture as it was under them', async () => {
    const key = fresh('mark-1')
    const { result, id } = await added(key)
    const marks = [pin('a', 'this padding should be 16px'), box]
    act(() => result.current.props(claude).onMarkUp(id, marks))
    const [image] = result.current.props(claude).images
    expect(image).toMatchObject({ name: 'shot.png', marks, width: 640, height: 400 })
    expect(image?.src).toBe(`data:image/png;base64,${Buffer.from(original).toString('base64')}`)
  })

  it('sends it with its marks drawn into its pixels, and the pins’ notes under the person’s words', async () => {
    const key = fresh('mark-2')
    const { result, id } = await added(key)
    act(() =>
      result.current.props(claude).onMarkUp(id, [pin('a', 'this padding should be 16px'), pin('b', ''), pin('c', 'make 2 match 1')]),
    )
    let message: ReturnType<typeof takeMessage> = null
    await waitFor(() => {
      act(() => {
        message = takeMessage(key, result.current, claude, 'Fix the spacing.')
      })
      expect(message).not.toBeNull()
    })
    expect(message!.words).toBe('Fix the spacing.\n\n1: this padding should be 16px\n3: make 2 match 1')
    expect(message!.outgoing.sent).toEqual([{ data: Buffer.from(marked).toString('base64'), name: 'shot.png' }])
    expect(message!.outgoing.pictures[0]).toMatchObject({ digest: digest(marked), name: 'shot.png' })
    // The thread draws it with the marks, from its own bytes.
    expect(previewOf(digest(marked))).toMatch(/^data:image\/png/)
  })

  it('sends the notes alone where nothing else was said, and none where no pin has one', async () => {
    const key = fresh('mark-3')
    const { result, id } = await added(key)
    act(() => result.current.props(claude).onMarkUp(id, [pin('a', ''), box]))
    let message: ReturnType<typeof takeMessage> = null
    await waitFor(() => {
      act(() => {
        message = takeMessage(key, result.current, claude, 'Fix it.')
      })
      expect(message).not.toBeNull()
    })
    expect(message!.words).toBe('Fix it.')
  })

  it('holds the message back until its marks are drawn into it, and says so', async () => {
    const key = fresh('mark-4')
    let finish: (() => void) | null = null
    const slow: Flatten = () => new Promise((resolve) => (finish = () => resolve({ bytes: marked, type: 'image/png' })))
    const { result, id } = await added(key, slow)
    act(() => result.current.props(claude).onMarkUp(id, [box]))
    // Drawn behind the press, once it is painted: the press itself starts none.
    expect(finish).toBeNull()
    await waitFor(() => expect(finish).not.toBeNull())
    let outgoing: ReturnType<typeof result.current.take> = null
    act(() => {
      outgoing = result.current.take(claude)
    })
    expect(outgoing).toBeNull()
    expect(result.current.props(claude).fileNote).toBe(text.stillReading)
    await act(async () => finish?.())
    await waitFor(() => expect(result.current.take(claude)).not.toBeNull())
  })

  it('draws the marks again where Undo brings back an image whose drawing finished while it was off', async () => {
    const key = fresh('mark-12')
    let finish: (() => void) | null = null
    const slow: Flatten = () => new Promise((resolve) => (finish = () => resolve({ bytes: marked, type: 'image/png' })))
    const { result, id } = await added(key, slow)
    act(() => result.current.props(claude).onMarkUp(id, [box]))
    await waitFor(() => expect(finish).not.toBeNull())
    act(() => result.current.props(claude).onRemoveImage(id))
    // The drawing ends with the image off: its result has nowhere to go.
    await act(async () => finish?.())
    await new Promise((resolve) => setTimeout(resolve, 100))
    finish = null
    act(() => void draftHistory(key).undo(() => undefined))
    expect(result.current.props(claude).images[0]).toMatchObject({ name: 'shot.png', marks: [box] })
    // Held back, not stuck: it is drawn again, and then it goes with its marks in it.
    await waitFor(() => expect(finish).not.toBeNull())
    let early: ReturnType<typeof result.current.take> = null
    act(() => {
      early = result.current.take(claude)
    })
    expect(early).toBeNull()
    await act(async () => finish?.())
    await waitFor(() => expect(result.current.take(claude)).toMatchObject({ sent: [{ data: Buffer.from(marked).toString('base64') }] }))
  })

  const savedImage = {
    name: 'old.png',
    mediaType: 'image/png',
    data: Buffer.from(original).toString('base64'),
    digest: digest(original),
    bytes: original.length,
    width: 640,
    height: 400,
    marks: [box],
  }

  it('keeps the images kept with a draft when one is added while they are read: both are there, the kept ones first', async () => {
    const key = fresh('mark-13')
    let arrive: (kept: Awaited<ReturnType<typeof draftImages.read>>) => void = () => undefined
    kept.set(key, new Promise((resolve) => (arrive = resolve)))
    const { result } = renderHook(() => useAttachments(key, noFiles, asIs, drawnAs))
    act(() => result.current.props(claude).onAddFiles([fileOf(original, 'new.png')]))
    await waitFor(() => expect(result.current.props(claude).images[0]?.src).toBeDefined())
    vi.mocked(draftImages.write).mockClear()
    await act(async () => arrive([savedImage]))
    await waitFor(() => expect(result.current.props(claude).images.map((one) => one.name)).toEqual(['old.png', 'new.png']))
    await waitFor(() =>
      expect(draftImages.write).toHaveBeenLastCalledWith(key, [
        expect.objectContaining({ name: 'old.png' }),
        expect.objectContaining({ name: 'new.png' }),
      ]),
    )
  })

  it('sends at once while the images kept with the draft are read, and forgets them as they arrive: they were not in the message', async () => {
    const key = fresh('mark-14')
    let arrive: (kept: Awaited<ReturnType<typeof draftImages.read>>) => void = () => undefined
    kept.set(key, new Promise((resolve) => (arrive = resolve)))
    const { result } = renderHook(() => useAttachments(key, noFiles, asIs, drawnAs))
    // Nothing is held back for them.
    let outgoing: ReturnType<typeof result.current.take> = null
    act(() => {
      outgoing = result.current.take(claude)
    })
    expect(outgoing).toMatchObject({ sent: [], pictures: [] })
    act(() => result.current.clear())
    vi.mocked(draftImages.write).mockClear()
    await act(async () => arrive([savedImage]))
    // Not in the next draft; and the store is told to forget them.
    await waitFor(() => expect(draftImages.write).toHaveBeenCalledWith(key, []))
    expect(result.current.props(claude).images).toEqual([])
  })

  it('holds it back, saying why, where its marks couldn’t be drawn in', async () => {
    const key = fresh('mark-5')
    const { result, id } = await added(key, async () => null)
    act(() => result.current.props(claude).onMarkUp(id, [box]))
    await waitFor(() => {
      act(() => {
        result.current.take(claude)
      })
      expect(result.current.props(claude).fileNote).toBe(text.unmarkable('shot.png'))
    })
    expect(result.current.take(claude)).toBeNull()
  })

  it('goes through the limits every image does: one drawn too large is made smaller, or refused', async () => {
    const big: Flatten = async () => ({ bytes: png(640, 400, MESSAGE_IMAGES.bytes), type: 'image/png' })
    const smaller: Shrink = async () => ({ bytes: png(320, 200), type: 'image/png' })
    const base64 = Buffer.from(original).toString('base64')
    await expect(readMarked({ name: 'shot.png', data: base64 }, [box], smaller, big)).resolves.toMatchObject({
      ok: true,
      image: { width: 320, height: 200 },
    })
    await expect(readMarked({ name: 'shot.png', data: base64 }, [box], asIs, big)).resolves.toEqual({
      ok: false,
      note: text.tooLarge('shot.png'),
    })
  })

  it('takes the picture back as it was with Undo, and marks it again with Redo, in the composer’s one history', async () => {
    const key = fresh('mark-6')
    const { result, id } = await added(key)
    const first = [pin('a', 'one')]
    const second = [pin('a', 'one'), box]
    act(() => result.current.props(claude).onMarkUp(id, first))
    act(() => result.current.props(claude).onMarkUp(id, second))
    const marks = () => result.current.props(claude).images[0]?.marks
    expect(marks()).toEqual(second)
    act(() => void draftHistory(key).undo(() => undefined))
    expect(marks()).toEqual(first)
    act(() => void draftHistory(key).undo(() => undefined))
    // The image without its marks, as it was added.
    expect(result.current.props(claude).images[0]).toMatchObject({ name: 'shot.png' })
    expect(marks()).toBeUndefined()
    act(() => void draftHistory(key).redo(() => undefined))
    expect(marks()).toEqual(first)
    // Done with no change is no step.
    act(() => result.current.props(claude).onMarkUp(id, first))
    act(() => void draftHistory(key).undo(() => undefined))
    expect(marks()).toBeUndefined()
  })

  it('takes the marks off where Done leaves none, and sends the picture as it was', async () => {
    const key = fresh('mark-7')
    const { result, id } = await added(key)
    act(() => result.current.props(claude).onMarkUp(id, [box]))
    act(() => result.current.props(claude).onMarkUp(id, []))
    expect(result.current.props(claude).images[0]?.marks).toBeUndefined()
    let outgoing: ReturnType<typeof result.current.take> = null
    act(() => {
      outgoing = result.current.take(claude)
    })
    expect(outgoing).toMatchObject({ sent: [{ data: Buffer.from(original).toString('base64') }] })
  })

  it('stays editable until it is sent: where Althar didn’t take the message, it is back with its marks, the original under them', async () => {
    const key = fresh('mark-8')
    const { result, id } = await added(key)
    const marks = [pin('a', 'kept')]
    act(() => result.current.props(claude).onMarkUp(id, marks))
    let outgoing: ReturnType<typeof result.current.take> = null
    await waitFor(() => {
      act(() => {
        outgoing = result.current.take(claude)
      })
      expect(outgoing).not.toBeNull()
    })
    act(() => result.current.clear())
    expect(result.current.props(claude).images).toEqual([])
    act(() => result.current.giveBack(outgoing!))
    const [image] = result.current.props(claude).images
    expect(image).toMatchObject({ name: 'shot.png', marks })
    expect(image?.src).toBe(`data:image/png;base64,${Buffer.from(original).toString('base64')}`)
    // And goes again with its marks drawn in.
    await waitFor(() => expect(result.current.take(claude)).toMatchObject({ sent: [{ data: Buffer.from(marked).toString('base64') }] }))
  })

  it('offers no marking for an image the window holds none of the bytes of', () => {
    const key = fresh('mark-9')
    const { result } = renderHook(() => useAttachments(key, noFiles, asIs, drawnAs))
    act(() =>
      result.current.restore({
        pictures: [{ digest: 'd'.repeat(64), mediaType: 'image/png', bytes: 68, width: 1, height: 1, name: 'kept.png', unkept: null }],
        files: [],
      }),
    )
    expect(result.current.props(claude).images[0]).toMatchObject({ markable: false })
    act(() => result.current.props(claude).onMarkUp(result.current.props(claude).images[0]!.id, [box]))
    expect(result.current.props(claude).images[0]?.marks).toBeUndefined()
  })

  it('is kept with the draft, original and marks, and comes back after a restart, drawn into again for sending', async () => {
    const key = fresh('mark-10')
    const other = fresh('mark-11')
    vi.mocked(draftImages.write).mockClear()
    const { result, id } = await added(key)
    const marks = [pin('a', 'kept'), box]
    act(() => result.current.props(claude).onMarkUp(id, marks))
    await waitFor(() =>
      expect(draftImages.write).toHaveBeenLastCalledWith(key, [
        expect.objectContaining({ name: 'shot.png', digest: digest(original), data: Buffer.from(original).toString('base64'), marks }),
      ]),
    )
    // The window comes back: what was kept is what the draft holds, marks and all.
    kept.set(other, [
      {
        name: 'shot.png',
        mediaType: 'image/png',
        data: Buffer.from(original).toString('base64'),
        digest: digest(original),
        bytes: original.length,
        width: 640,
        height: 400,
        marks,
      },
    ])
    const back = renderHook(() => useAttachments(other, noFiles, asIs, drawnAs))
    await waitFor(() => expect(back.result.current.props(claude).images[0]).toMatchObject({ name: 'shot.png', marks, width: 640 }))
    await waitFor(() =>
      expect(back.result.current.take(claude)).toMatchObject({ sent: [{ data: Buffer.from(marked).toString('base64') }] }),
    )
  })
})
