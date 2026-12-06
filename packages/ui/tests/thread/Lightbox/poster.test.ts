import { afterEach, describe, expect, it, vi } from 'vitest'

const bitmap = (width: number, height: number) => ({ width, height, close: vi.fn() })

const install = (options: { ok?: boolean; context?: boolean; throw?: boolean } = {}) => {
  const created: Array<{ resizeWidth?: number; resizeHeight?: number }> = []
  vi.stubGlobal(
    'fetch',
    vi.fn(async () => {
      if (options.throw) throw new Error('offline')
      return {
        ok: options.ok !== false,
        blob: async () => new Blob(['gif']),
      }
    }),
  )
  vi.stubGlobal(
    'createImageBitmap',
    vi.fn(async (_blob: Blob, resize: { resizeWidth?: number; resizeHeight?: number } = {}) => {
      created.push(resize)
      return bitmap(resize.resizeWidth ?? 100, resize.resizeHeight ?? 40)
    }),
  )
  vi.stubGlobal(
    'OffscreenCanvas',
    class {
      width: number
      height: number
      constructor(width: number, height: number) {
        this.width = width
        this.height = height
      }
      getContext() {
        return options.context === false ? null : { drawImage() {} }
      }
      async convertToBlob() {
        return new Blob(['png'], { type: 'image/png' })
      }
    },
  )
  return created
}

describe('a still poster of a recording', () => {
  afterEach(() => {
    vi.unstubAllGlobals()
    vi.resetModules()
  })

  it('keeps the first frame, scaled down, and remembers it', async () => {
    const created = install()
    const { recordingPoster: poster } = await import('../../../src/thread/Lightbox/poster')
    const first = poster('clip-a', 2240, 20)
    const again = poster('clip-a', 2240, 20)
    expect(again).toBe(first)
    expect(await first).toBeInstanceOf(Blob)
    expect(created[0]).toMatchObject({ resizeWidth: 1120 })
    expect(fetch).toHaveBeenCalledTimes(1)
  })

  it('uses the image’s own size where none was given, and gives up where it cannot draw', async () => {
    install()
    const { recordingPoster: poster } = await import('../../../src/thread/Lightbox/poster')
    expect(await poster('clip-b')).toBeInstanceOf(Blob)
    vi.unstubAllGlobals()
    install({ ok: false })
    const missed = await import('../../../src/thread/Lightbox/poster')
    expect(await missed.recordingPoster('clip-c')).toBeNull()
    expect(await missed.recordingPoster('clip-c')).toBeNull()
    vi.unstubAllGlobals()
    install({ context: false })
    const blank = await import('../../../src/thread/Lightbox/poster')
    expect(await blank.recordingPoster('clip-d')).toBeNull()
    vi.unstubAllGlobals()
    install({ throw: true })
    const broken = await import('../../../src/thread/Lightbox/poster')
    expect(await broken.recordingPoster('clip-e')).toBeNull()
  })

  it('forgets the oldest poster once it is keeping more than it should', async () => {
    install()
    const { recordingPoster: poster } = await import('../../../src/thread/Lightbox/poster')
    const made = []
    for (let index = 0; index < 17; index++) made.push(poster(`clip-${index}`))
    await Promise.all(made)
    expect(fetch).toHaveBeenCalledTimes(17)
  })
})
