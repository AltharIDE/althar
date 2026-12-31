import { act, renderHook, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { type CanvasAnchor, LINE_COMMENTS } from '@althar/contracts'

import type { Picked } from '../../../../src/main/browser/picked'
import {
  canvasCommentsOf,
  canvasPlace,
  commentsOf,
  commentsText,
  composerComment,
  cropOf,
  cropsOf,
  type DiffDraft,
  drop,
  forgetComments,
  gather,
  type GatheredComment,
  giveBackLines,
  isDiffDraft,
  markEarlier,
  type PageSpot,
  pageCommentsOf,
  rewrite,
  readingCommentCrops,
  savePageComment,
  takeComments,
  takeOff,
  toLineComment,
  useComments,
  withComments,
} from '../../../../src/renderer/shared/composer/comments'
import { draftCrop } from '../../../../src/renderer/shared/composer/draftCrops'
import { draftHistory, draftOf, setDraftText } from '../../../../src/renderer/shared/composer/drafts'
import { useAttachments } from '../../../../src/renderer/shared/composer/useAttachments'
import { takeMessage } from '../../../../src/renderer/shared/conversation/useComposer'
import type { ReadImage } from '../../../../src/renderer/shared/items/images'

/*
 * Comments gathered for a conversation's agent (ADR-100): kept by the
 * thread's draft, numbered by their place, and sent after the person's
 * words, each with what it is on, the page and its size, and its crop.
 */

afterEach(forgetComments)

const be32 = (n: number) => [(n >>> 24) & 0xff, (n >> 16) & 0xff, (n >> 8) & 0xff, n & 0xff]
/** A PNG's signature and header: enough for its kind and size. */
const png = (width: number, height: number) =>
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
  ])
const dataUrl = (bytes: Uint8Array) => `data:image/png;base64,${Buffer.from(bytes).toString('base64')}`

const picked: Picked = {
  selector: 'main > div.banner',
  label: 'div.banner',
  text: 'Something went wrong. Try again.',
  rect: { x: 24, y: 124, width: 592, height: 56 },
  font: '15px · 400 · Inter Variable',
  colour: '#26262b',
  background: '#f6e3e1',
  page: { width: 639, height: 702 },
}

const crop: ReadImage = {
  name: 'comment-1.png',
  mediaType: 'image/png',
  data: 'AAAA',
  digest: 'a'.repeat(64),
  bytes: 3,
  width: 616,
  height: 80,
  src: 'data:image/png;base64,AAAA',
}

const comment = (id: string, note: string, more: Partial<GatheredComment> = {}): GatheredComment => ({
  id,
  note,
  on: { kind: 'page', picked, address: 'http://localhost:5173/refunds', viewport: 'fit' },
  crop,
  ...more,
})

describe('comments waiting in a draft', () => {
  it('gather in order, numbered by their place, and move up a number when one before goes', () => {
    gather('task:t', comment('a', 'First'))
    gather('task:t', comment('b', 'Second'))
    gather('task:other', comment('c', 'Elsewhere'))
    expect(commentsOf('task:t').map((one) => one.note)).toEqual(['First', 'Second'])
    drop('task:t', 'a')
    expect(commentsOf('task:t').map((one, index) => composerComment(one, index + 1).n)).toEqual([1])
    expect(commentsOf('task:other')).toHaveLength(1)
  })

  it('come back where they were, crop and all, with Undo after one is taken off its composer', () => {
    const write = vi.spyOn(draftCrop, 'write').mockResolvedValue('crop-a')
    const remove = vi.spyOn(draftCrop, 'remove').mockResolvedValue(undefined)
    try {
      gather('task:undo', comment('a', 'First', { cropId: 'crop-a' }))
      gather('task:undo', comment('b', 'Second'))
      takeOff('task:undo', 'a')
      expect(commentsOf('task:undo').map((one) => one.note)).toEqual(['Second'])
      expect(remove).toHaveBeenCalledWith('crop-a')
      expect(draftHistory('task:undo').undo(() => undefined)).toBe(true)
      expect(commentsOf('task:undo').map((one) => one.note)).toEqual(['First', 'Second'])
      expect(commentsOf('task:undo')[0]?.crop).toBe(crop)
      // Its crop is kept again, so it lasts as long as it would have.
      expect(write).toHaveBeenCalledWith('crop-a', crop)
      expect(draftHistory('task:undo').redo(() => undefined)).toBe(true)
      expect(commentsOf('task:undo').map((one) => one.note)).toEqual(['Second'])
    } finally {
      write.mockRestore()
      remove.mockRestore()
    }
  })

  it('change their words, and their spot where it was found again', () => {
    gather('task:t', comment('a', 'First'))
    rewrite('task:t', 'a', 'First, again')
    expect(commentsOf('task:t')[0]?.note).toBe('First, again')
    rewrite('task:t', 'a', 'Moved', { on: { ...(comment('a', '').on as PageSpot), viewport: 'phone' }, crop: null })
    expect(commentsOf('task:t')[0]).toMatchObject({ note: 'Moved', crop: null, on: { viewport: 'phone' } })
  })

  it('are taken as their message goes, and come back first where Althar didn’t take it', () => {
    gather('task:t', comment('a', 'First'))
    const batch = takeComments('task:t')
    expect(commentsOf('task:t')).toEqual([])
    gather('task:t', comment('b', 'Made since'))
    batch.finish(false)
    expect(commentsOf('task:t').map((one) => one.id)).toEqual(['a', 'b'])
  })
  it('restores comment-only drafts synchronously, keeping their order and original anchors', () => {
    const key = 'thread:restart'
    const page = comment('page', 'Check the banner', { on: { kind: 'page', picked, address: 'https://example.com/', viewport: 'phone' } })
    const line: GatheredComment = {
      id: 'diff',
      note: 'Check the new call',
      crop: null,
      on: {
        kind: 'diff',
        line: { path: 'src/pay.ts', side: 'old', start: 2, end: 2, under: 1, code: [{ kind: 'removed', text: 'charge()' }] },
      },
    }
    const canvas: GatheredComment = {
      id: 'canvas',
      note: 'Check this title',
      crop: null,
      on: {
        kind: 'canvas',
        canvasId: 'cnv_1',
        name: 'sign-in',
        title: 'Sign-in flow',
        version: 2,
        anchor: { kind: 'passage', text: 'Continue', heading: 'Sign in' },
      },
    }
    for (const one of [page, line, canvas]) gather(key, one)
    gather('thread:other', comment('other', 'Stays with its thread'))
    markEarlier(
      key,
      new Map([
        ['diff', true],
        ['canvas', true],
      ]),
    )
    expect(window.localStorage.getItem('althar.drafts.comments:' + key)).not.toContain(crop.src)

    forgetComments(false)
    const restored = commentsOf(key)
    expect(restored.map(({ id, note, on }) => ({ id, note, on }))).toEqual(
      [page, line, canvas].map(({ id, note, on }) => ({ id, note, on })),
    )
    expect(draftOf(key).text).toBe('')
    expect(composerComment(restored[0]!, 1).status).toBe('Crop is gone')
    expect(composerComment(restored[1]!, 2).status).toBe('On an earlier version')
    expect(composerComment(restored[2]!, 3).status).toBe('On an earlier version')
    expect(canvasCommentsOf(restored)).toEqual([])
    expect(commentsText(restored, 0, false)).toContain('Check this title')
    expect(commentsOf('thread:other').map((one) => one.id)).toEqual(['other'])
  })

  it('keeps comments through an interrupted send, and clears accepted or removed comments on restart', () => {
    const key = 'thread:interrupted'
    setDraftText(key, 'Draft words')
    gather(key, comment('a', 'Send me'))
    gather(key, comment('b', 'Remove me'))
    expect(takeComments(key).taken).toHaveLength(2)
    expect(commentsOf(key)).toHaveLength(0)
    forgetComments(false)
    expect(draftOf(key).text).toBe('Draft words')
    expect(commentsOf(key).map((one) => one.id)).toEqual(['a', 'b'])

    drop(key, 'b')
    takeComments(key).finish(true)
    forgetComments(false)
    expect(commentsOf(key)).toEqual([])
  })

  /** A crop kept from before, read back as the test says: `give` it, or null where it is gone. */
  const heldCrop = () => {
    let give: (read: ReadImage | null) => void = () => undefined
    const read = vi.spyOn(draftCrop, 'read').mockImplementation(
      () =>
        new Promise((resolve) => {
          give = resolve
        }),
    )
    return { read, give: (read: ReadImage | null) => give(read) }
  }

  it('come back with their crop when taken off while it was read, whether Undo comes before the crop is read or after', async () => {
    const write = vi.spyOn(draftCrop, 'write').mockResolvedValue('kept')
    const on = { kind: 'page', picked, address: 'https://example.com/', viewport: 'fit' } as const
    const history = (key: string) => draftHistory(key)
    const held = heldCrop()
    try {
      // Back at once, while its crop is still read: the crop lands on it, and is kept.
      savePageComment('thread:soon', null, 'Soon', on, dataUrl(png(616, 80)))
      takeOff('thread:soon', commentsOf('thread:soon')[0]?.id ?? '')
      expect(history('thread:soon').undo(() => undefined)).toBe(true)
      await waitFor(() => expect(commentsOf('thread:soon')[0]?.crop).toMatchObject({ width: 616, height: 80 }))
      expect(write).toHaveBeenCalled()
      // Back once its crop was read meanwhile: it comes back with it, kept again.
      write.mockClear()
      gather('thread:later', comment('later', 'Later', { crop: null, cropId: 'crop-later' }))
      forgetComments(false)
      const { unmount } = renderHook(() => useComments('thread:later'))
      await waitFor(() => expect(held.read).toHaveBeenCalledWith('crop-later'))
      takeOff('thread:later', 'later')
      await act(async () => held.give(crop))
      expect(write).not.toHaveBeenCalled()
      expect(history('thread:later').undo(() => undefined)).toBe(true)
      expect(commentsOf('thread:later')[0]).toMatchObject({ note: 'Later', crop: { width: 616, height: 80 } })
      expect(write).toHaveBeenCalledWith('crop-later', expect.objectContaining({ width: 616 }))
      unmount()
    } finally {
      write.mockRestore()
      held.read.mockRestore()
    }
  })

  it('are forgotten as their message is sent: Undo brings back none, nor one whose crop was read after', async () => {
    const key = 'thread:sent'
    const held = heldCrop()
    try {
      gather(key, comment('reading', 'Still read', { crop: null, cropId: 'crop-sent' }))
      gather(key, comment('read', 'Read'))
      forgetComments(false)
      const comments = renderHook(() => useComments(key))
      await waitFor(() => expect(held.read).toHaveBeenCalledWith('crop-sent'))
      takeOff(key, 'reading')
      takeOff(key, 'read')
      setDraftText(key, 'Look at these')
      const images = renderHook(() => useAttachments(key, { attach: async () => null, attachPasted: async () => [] }))
      // Nothing goes before the images its draft kept are read: it is taken as soon as they are.
      await waitFor(() => {
        act(() => {
          expect(takeMessage(key, images.result.current, { name: 'Claude', takes: true }, 'Look at these')).not.toBeNull()
        })
      })
      await act(async () => held.give(crop))
      expect(draftHistory(key).undo(() => undefined)).toBe(false)
      expect(commentsOf(key)).toEqual([])
      comments.unmount()
      images.unmount()
    } finally {
      held.read.mockRestore()
    }
  })

  it('keeps the chip visible while its crop is being saved', async () => {
    const key = 'thread:keeping-crop'
    let kept: (id: string) => void = () => undefined
    const write = vi.spyOn(draftCrop, 'write').mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          kept = resolve
        }),
    )
    try {
      savePageComment(
        key,
        null,
        'Check the banner',
        { kind: 'page', picked, address: 'https://example.com/', viewport: 'fit' },
        dataUrl(png(616, 80)),
      )
      await waitFor(() => expect(write).toHaveBeenCalled())
      expect(commentsOf(key)[0]).toMatchObject({ note: 'Check the banner', crop: null })
      expect(readingCommentCrops(key)).toBe(true)
      kept('saved')
      await waitFor(() => expect(readingCommentCrops(key)).toBe(false))
      expect(commentsOf(key)[0]?.crop).toMatchObject({ width: 616, height: 80 })
    } finally {
      write.mockRestore()
    }
  })

  it('marks a crop as gone when its bytes could not be restored, and still sends the note', async () => {
    const read = vi.spyOn(draftCrop, 'read').mockResolvedValue(null)
    try {
      gather('thread:crop', comment('a', 'The note survives', { crop: null, cropId: 'missing' }))
      forgetComments(false)
      const { result, unmount } = renderHook(() => useComments('thread:crop'))
      await waitFor(() => expect(result.current[0]).toMatchObject({ crop: null, cropLost: true, note: 'The note survives' }))
      unmount()
      const batch = takeComments('thread:crop')
      expect(batch.taken[0]).toMatchObject({ crop: null, cropLost: true, note: 'The note survives' })
      expect(commentsText(batch.taken, 0, true)).toContain('The note survives')
    } finally {
      read.mockRestore()
    }
  })
})

describe('a draft kept from before', () => {
  it('keeps what it can still read of what was saved, and leaves the rest', () => {
    const on = { kind: 'page', picked, address: 'https://example.com/', viewport: 'fit' } as const
    const saved = [
      { id: 'page', note: 'Keep me', on, cropId: 'crop_1' },
      'not a comment',
      { id: 1, note: 'No id', on },
      { id: 'no-spot', note: 'Nothing it is on' },
      { id: 'bad-page', note: 'A device no window has', on: { ...on, viewport: 'watch' } },
      {
        id: 'bad-version',
        note: 'x',
        on: { kind: 'canvas', canvasId: 'cnv_1', name: 'n', title: 't', version: '2', anchor: { kind: 'whole' } },
      },
      {
        id: 'bad-anchor',
        note: 'x',
        on: { kind: 'canvas', canvasId: 'cnv_1', name: 'n', title: 't', version: 2, anchor: { kind: 'corner' } },
      },
      { id: 'no-line', note: 'x', on: { kind: 'diff', line: 'src/pay.ts:2' } },
      { id: 'bad-line', note: 'x', on: { kind: 'diff', line: { path: 'src/pay.ts' } } },
      { id: 'elsewhere', note: 'On something this window doesn’t know', on: { kind: 'terminal' } },
    ]
    window.localStorage.setItem('althar.drafts.comments:thread:kept', JSON.stringify(saved))
    window.localStorage.setItem('althar.drafts.comments:thread:object', JSON.stringify({ id: 'page' }))
    window.localStorage.setItem('althar.drafts.comments:thread:torn', '[{"id":')
    expect(commentsOf('thread:kept')).toEqual([{ id: 'page', note: 'Keep me', on, crop: null, cropId: 'crop_1' }])
    expect(commentsOf('thread:object')).toEqual([])
    expect(commentsOf('thread:torn')).toEqual([])
  })
})

describe('comments on the lines of a change', () => {
  const key = 'thread:lines'
  const line = (n: number): DiffDraft => ({
    id: `line-${n}`,
    note: `Line ${n}`,
    crop: null,
    on: {
      kind: 'diff',
      line: { path: 'src/pay.ts', side: 'new', start: n, end: n, under: 0, code: [{ kind: 'added', text: 'charge()' }] },
    },
  })

  it('go with a message as many as one takes, those over it and those on pages waiting for the next', () => {
    gather(key, comment('page', 'On the page'))
    for (let n = 1; n <= LINE_COMMENTS.count + 2; n += 1) gather(key, line(n))
    const batch = takeComments(key, true)
    expect(batch.taken).toHaveLength(LINE_COMMENTS.count)
    expect(batch.taken.every(isDiffDraft)).toBe(true)
    expect(commentsOf(key).map((one) => one.id)).toEqual(['page', `line-${LINE_COMMENTS.count + 1}`, `line-${LINE_COMMENTS.count + 2}`])
    batch.finish(true)
    // Finished once: a second answer changes nothing.
    batch.finish(false)
    expect(commentsOf(key)).toHaveLength(3)
    // Nothing to take, nothing to finish.
    forgetComments()
    const none = takeComments(key, true)
    expect(none.taken).toEqual([])
    none.finish(false)
    expect(commentsOf(key)).toEqual([])
  })

  it('come back ahead of those waiting as their message is taken back to edit, and go again as it is sent', () => {
    gather(key, line(9))
    const sentAgain = giveBackLines(key, [toLineComment(line(1)), toLineComment(line(2))])
    expect(commentsOf(key).map((one) => one.note)).toEqual(['Line 1', 'Line 2', 'Line 9'])
    expect(commentsOf(key).filter(isDiffDraft).map(toLineComment)[0]).toEqual(toLineComment(line(1)))
    sentAgain()
    expect(commentsOf(key).map((one) => one.note)).toEqual(['Line 9'])
  })
})

describe('a comment on a page written again', () => {
  const key = 'thread:again'
  const spot: PageSpot = { kind: 'page', picked, address: 'https://example.com/', viewport: 'fit' }

  it('changes its words alone where no new picture was taken, and is nothing where it has gone', () => {
    savePageComment(key, null, 'First', spot, null)
    const id = commentsOf(key)[0]?.id ?? ''
    savePageComment(key, id, 'First, again', spot, null)
    expect(commentsOf(key)).toMatchObject([{ id, note: 'First, again' }])
    savePageComment(key, 'gone', 'Lost', spot, null)
    drop(key, 'gone')
    expect(commentsOf(key).map((one) => one.note)).toEqual(['First, again'])
  })

  it('takes its new picture in place of the old one, whose saved copy goes', async () => {
    const remove = vi.spyOn(draftCrop, 'remove').mockResolvedValue(undefined)
    const write = vi.spyOn(draftCrop, 'write').mockResolvedValue('saved')
    try {
      gather(key, comment('a', 'Old', { crop: null, cropId: 'crop_old', cropLost: true }))
      savePageComment(key, 'a', 'New', spot, dataUrl(png(10, 10)))
      expect(commentsOf(key)).toMatchObject([{ id: 'a', note: 'New', crop: null }])
      expect(commentsOf(key)[0]?.cropId).not.toBe('crop_old')
      expect(remove).toHaveBeenCalledWith('crop_old')
      await waitFor(() => expect(commentsOf(key)[0]?.crop).toMatchObject({ width: 10, height: 10 }))
      expect(write).toHaveBeenCalledOnce()
    } finally {
      remove.mockRestore()
      write.mockRestore()
    }
  })
})

describe('a comment’s chip and card', () => {
  it('show its crop small, its number and words, and every fact of the element as the lead gets it', () => {
    expect(composerComment(comment('a', 'Say what happened'), 2)).toEqual({
      id: 'a',
      n: 2,
      note: 'Say what happened',
      place: 'div.banner',
      crop: { src: crop.src, width: 616, height: 80 },
      facts: [
        { label: 'Element', value: 'div.banner', kind: 'code' },
        { label: 'Text', value: 'Something went wrong. Try again.', kind: 'quote' },
        { label: 'Size', value: '592 × 56' },
        { label: 'Font', value: '15px · 400 · Inter Variable' },
        { label: 'Colour', value: '#26262b', kind: 'colour' },
        { label: 'Background', value: '#f6e3e1', kind: 'colour' },
        { label: 'Page', value: 'localhost:5173/refunds at 639 × 702' },
        { label: 'Selector', value: 'main > div.banner', kind: 'code' },
      ],
    })
  })

  it('say the device’s size a comment was made at, and leave out words an element hasn’t', () => {
    const made = composerComment(
      comment('a', 'Too wide', {
        on: { kind: 'page', picked: { ...picked, text: '' }, address: 'https://althar.ai/', viewport: 'phone' },
        crop: null,
      }),
      1,
    )
    expect(made.crop).toBeUndefined()
    expect(made.facts.find((fact) => fact.label === 'Text')).toBeUndefined()
    expect(made.facts.find((fact) => fact.label === 'Page')?.value).toBe('althar.ai at 390 × 844')
  })
})

describe('what the agent reads', () => {
  it('is the person’s words first, then each comment with what it is on, its page and size, and which picture is its crop', () => {
    const phone = comment('b', 'Line the amount up\nwith the header’s.', {
      on: {
        kind: 'page',
        picked: { ...picked, label: 'li.refund', selector: 'ul > li.refund', text: '' },
        address: 'http://localhost:5173/refunds',
        viewport: 'phone',
      },
    })
    expect(withComments('Two things on the refunds page.', [comment('a', 'Say what happened.'), phone], 1, true)).toBe(
      [
        'Two things on the refunds page.',
        '2 comments on pages:',
        [
          '1. Say what happened.',
          '   - On `div.banner` (“Something went wrong. Try again.”), 592 × 56',
          '   - Selector: `main > div.banner`',
          '   - Page: http://localhost:5173/refunds at 639 × 702',
          '   - Picture 2 of those attached.',
        ].join('\n'),
        [
          '2. Line the amount up',
          '   with the header’s.',
          '   - On `li.refund`, 592 × 56',
          '   - Selector: `ul > li.refund`',
          '   - Page: http://localhost:5173/refunds at 390 × 844 (phone)',
          '   - Picture 3 of those attached.',
        ].join('\n'),
      ].join('\n\n'),
    )
  })

  it('says no picture where pictures don’t go, or a comment has no crop, and is the comments alone with no words', () => {
    const said = withComments('  ', [comment('a', 'Say what happened.', { crop: null }), comment('b', 'And this.')], 0, false)
    expect(said.startsWith('2 comments on pages:')).toBe(true)
    expect(said).not.toContain('Picture')
    expect(commentsText([comment('a', 'One.', { crop: null }), comment('b', 'Two.')], 0, true)).toContain('Picture 1 of those attached.')
    expect(withComments('Just words', [], 0, true)).toBe('Just words')
  })

  it('gets the crops after the person’s own pictures, by their bytes', () => {
    const { sent, pictures } = cropsOf([comment('a', 'One.'), comment('b', 'Two.', { crop: null })])
    expect(sent).toEqual([{ data: 'AAAA', name: 'comment-1.png' }])
    expect(pictures).toEqual([
      { digest: 'a'.repeat(64), mediaType: 'image/png', bytes: 3, width: 616, height: 80, name: 'comment-1.png', unkept: null },
    ])
  })
})

describe('a crop the main process drew', () => {
  it('is read as an image to send, by its own bytes', async () => {
    const read = await cropOf(dataUrl(png(616, 80)), 1, async () => null)
    expect(read).toMatchObject({ name: 'comment-1.png', mediaType: 'image/png', width: 616, height: 80 })
    expect(read?.digest).toMatch(/^[0-9a-f]{64}$/)
  })

  it('is none where there was none, or it isn’t a PNG’s data address', async () => {
    expect(await cropOf(null, 1)).toBeNull()
    expect(await cropOf('data:image/svg+xml;base64,PHN2Zy8+', 1)).toBeNull()
    expect(await cropOf('https://example.com/x.png', 1)).toBeNull()
  })
})

describe('a comment on a canvas', () => {
  const onCanvas = (id: string, note: string, anchor: CanvasAnchor = { kind: 'whole' }): GatheredComment => ({
    id,
    note,
    on: { kind: 'canvas', canvasId: 'cnv_1', name: 'sign-in-flow', title: 'Sign-in flow', version: 2, anchor },
    crop: null,
  })
  const passage = onCanvas('b', 'Say Sign in', { kind: 'passage', text: 'Continue', heading: 'Sign in' })

  it('says where it points: the whole canvas, the words it is on, an area, or the element by its label', () => {
    expect(canvasPlace({ kind: 'whole' })).toBe('Whole canvas')
    expect(canvasPlace({ kind: 'passage', text: 'Continue', heading: null })).toBe('“Continue”')
    expect(canvasPlace({ kind: 'area', x: 0, y: 0, width: 0.5, height: 0.5 })).toBe('An area of it')
    expect(canvasPlace({ kind: 'element', selector: 'main > button', label: 'button.continue', text: 'Continue' })).toBe('button.continue')
  })

  it('shows on its chip and card the canvas’s title, its name and version, and the words it is on', () => {
    expect(composerComment(passage, 1)).toEqual({
      id: 'b',
      n: 1,
      note: 'Say Sign in',
      place: 'Sign-in flow',
      facts: [
        { label: 'Canvas', value: 'sign-in-flow v2', kind: 'code' },
        { label: 'On', value: 'Continue', kind: 'quote' },
      ],
    })
    expect(composerComment(onCanvas('a', 'Shorter'), 2).facts).toEqual([{ label: 'Canvas', value: 'sign-in-flow v2', kind: 'code' }])
  })

  it('is sent for the runtime to keep with the message, apart from those on pages, which a page pins', () => {
    const page = comment('p', 'On the page')
    const all = [onCanvas('a', 'Shorter'), page, passage]
    expect(canvasCommentsOf(all)).toEqual([
      { canvasId: 'cnv_1', version: 2, anchor: { kind: 'whole' }, body: 'Shorter' },
      { canvasId: 'cnv_1', version: 2, anchor: { kind: 'passage', text: 'Continue', heading: 'Sign in' }, body: 'Say Sign in' },
    ])
    expect(pageCommentsOf(all).map((one) => one.id)).toEqual(['p'])
  })

  it('on a part of a board, shows and reads what the board drew of it, and leaves out what it didn’t', () => {
    const anchor: CanvasAnchor = {
      kind: 'element',
      selector: 'main > button.continue',
      label: 'button.continue',
      text: 'Continue',
      page: 'Sign in',
      board: 'Desktop',
    }
    const part: GatheredComment = {
      id: 'e',
      note: 'Bigger',
      crop,
      on: { kind: 'canvas', canvasId: 'cnv_1', name: 'sign-in-flow', title: 'Sign-in flow', version: 2, anchor, picked },
    }
    expect(composerComment(part, 1)).toEqual({
      id: 'e',
      n: 1,
      note: 'Bigger',
      place: 'button.continue on Desktop',
      crop: { src: crop.src, width: 616, height: 80 },
      facts: [
        { label: 'Canvas', value: 'sign-in-flow v2', kind: 'code' },
        { label: 'Board', value: 'Desktop · Sign in' },
        { label: 'Element', value: 'button.continue', kind: 'code' },
        { label: 'Text', value: 'Continue', kind: 'quote' },
        { label: 'Size', value: '592 × 56' },
        { label: 'Font', value: '15px · 400 · Inter Variable' },
        { label: 'Colour', value: '#26262b', kind: 'colour' },
        { label: 'Background', value: '#f6e3e1', kind: 'colour' },
        { label: 'Selector', value: 'main > button.continue', kind: 'code' },
      ],
    })
    expect(commentsText([part], 1, true)).toBe(
      [
        'A comment on a canvas:',
        [
          '1. Bigger',
          '   - On canvas sign-in-flow v2: button.continue on Desktop',
          '   - On `button.continue` (“Continue”), 592 × 56',
          '   - Selector: `main > button.continue`',
          '   - Board: Desktop on the page Sign in, 639 × 702',
          '   - Picture 2 of those attached.',
        ].join('\n'),
      ].join('\n\n'),
    )

    // A part with no words, on no board, drawn plainly: only what there is.
    const plain: GatheredComment = {
      id: 'g',
      note: 'Point it right',
      crop: null,
      on: {
        kind: 'canvas',
        canvasId: 'cnv_1',
        name: 'sign-in-flow',
        title: 'Sign-in flow',
        version: 2,
        anchor: { kind: 'element', selector: 'svg > g.arrow', label: 'g.arrow', text: '' },
        picked: { ...picked, font: '', colour: '', background: '' },
      },
    }
    expect(composerComment(plain, 1)).toMatchObject({
      place: 'Sign-in flow',
      facts: [
        { label: 'Canvas', value: 'sign-in-flow v2', kind: 'code' },
        { label: 'Element', value: 'g.arrow', kind: 'code' },
        { label: 'Size', value: '592 × 56' },
        { label: 'Selector', value: 'svg > g.arrow', kind: 'code' },
      ],
    })
    const { picked: _picked, ...unmeasured } = plain.on as Extract<GatheredComment['on'], { kind: 'canvas' }>
    expect(commentsText([{ ...plain, on: unmeasured }], 0, true)).toBe(
      [
        'A comment on a canvas:',
        ['1. Point it right', '   - On canvas sign-in-flow v2: g.arrow', '   - On `g.arrow`', '   - Selector: `svg > g.arrow`'].join('\n'),
      ].join('\n\n'),
    )
  })

  it('on a part of a board, is read the same after a restart, with what the board drew of it', () => {
    const key = 'thread:board-restart'
    const anchor: CanvasAnchor = {
      kind: 'element',
      selector: 'main > button',
      label: 'button',
      text: 'Go',
      page: 'Sign in',
      board: 'Desktop',
    }
    gather(key, {
      id: 'e',
      note: 'Bigger',
      crop: null,
      on: { kind: 'canvas', canvasId: 'cnv_1', name: 'sign-in-flow', title: 'Sign-in flow', version: 2, anchor, picked },
    })
    const before = commentsText(commentsOf(key), 0, true)
    expect(before).toContain('Board: Desktop on the page Sign in, 639 × 702')
    forgetComments(false)
    expect(commentsText(commentsOf(key), 0, true)).toBe(before)
    expect(commentsOf(key)[0]?.on).toMatchObject({ picked })

    // What the board drew, unreadable as it was kept: the comment stays, without it.
    window.localStorage.setItem(
      'althar.drafts.comments:thread:board-torn',
      JSON.stringify([{ id: 'e', note: 'Bigger', on: { ...commentsOf(key)[0]?.on, picked: { label: 'button' } } }]),
    )
    expect(commentsOf('thread:board-torn')).toEqual([
      {
        id: 'e',
        note: 'Bigger',
        crop: null,
        on: { kind: 'canvas', canvasId: 'cnv_1', name: 'sign-in-flow', title: 'Sign-in flow', version: 2, anchor },
      },
    ])
  })

  it('is read by the agent with the canvas, its version and where it points, among those on pages', () => {
    expect(commentsText([passage], 0, true)).toBe(
      ['A comment on a canvas:', '1. Say Sign in\n   - On canvas sign-in-flow v2: “Continue”'].join('\n\n'),
    )
    const said = commentsText([onCanvas('a', 'Shorter,\nplease'), comment('p', 'On the page')], 0, true)
    expect(said.startsWith('2 comments:')).toBe(true)
    expect(said).toContain('1. Shorter,\n   please\n   - On canvas sign-in-flow v2: Whole canvas')
    expect(said).toContain('   - Picture 1 of those attached.')
  })
})
