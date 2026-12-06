// @vitest-environment node
import { mkdir, mkdtemp, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { readBoards } from '@althar/contracts'
import { removeTree } from '@althar/testing'
import { describe, expect, it } from 'vitest'

import { groundDownloadOf } from '../../../src/main/canvases/boards'
import { boardOutputs, boardPrint, reserveFolder, safeName, safeStoredPath } from '../../../src/main/canvases/downloadFiles'
import { BOARD_SCALES, boardFileName, boardFormats, drawsAt, pixelsOf, sized } from '../../../src/overlay/boardDownload'

const target = { canvasId: `cnv_${'ab'.repeat(16)}`, version: 3 }

describe('canvas download names', () => {
  it('makes labels safe on every OS and keeps portable source paths as they are', () => {
    expect(safeName('  Week / Night:  ')).toBe('Week _ Night_')
    expect(safeName('...')).toBe('Untitled')
    expect(safeName('NuL.txt')).toBe('_NuL.txt')
    expect(safeName('COM¹')).toBe('_COM¹')
    expect(safeStoredPath('assets/last look.png')).toBe(true)
    for (const path of [
      '',
      '/',
      '../secret',
      'x/../secret',
      'x/./secret',
      '/tmp/secret',
      'x//secret',
      'x/',
      'C:secret',
      'x/NUL.txt',
      'x/name.',
      'x/name ',
      'x/file:stream',
      'x\\y',
      '\\server\\share',
    ]) {
      expect(safeStoredPath(path), path).toBe(false)
    }
  })

  it('reserves a new folder even when two downloads ask for the same name', async () => {
    const root = await mkdtemp(join(tmpdir(), 'althar-download-'))
    try {
      await mkdir(join(root, 'login'))
      await writeFile(join(root, 'login-2'), '')
      const paths = await Promise.all([reserveFolder(root, 'login'), reserveFolder(root, 'login')])
      expect(paths.toSorted()).toEqual([join(root, 'login-3'), join(root, 'login-4')])
    } finally {
      await removeTree(root)
    }
  })
})

const read = readBoards(
  JSON.stringify({
    pages: [
      {
        name: 'Desk/top',
        boards: [
          { name: 'Mockup?', file: 'dark & light.html', width: 1440, height: 900 },
          { name: 'mockup*', file: 'poster.svg', width: 420, height: 640 },
        ],
      },
      { name: 'desk:top', boards: [{ name: 'COM1', file: 'narrow.html', width: 390, height: 844 }] },
    ],
  }),
  () => true,
)
if (!read.ok) throw new Error(read.why)
const outputs = boardOutputs(read.boards)

describe('downloading boards', () => {
  it('plans a PNG per board with distinct page and board names', () => {
    expect(outputs.map(({ page, name, board }) => [page, name, board.file])).toEqual([
      ['Desk_top', 'Mockup_.png', 'dark & light.html'],
      ['Desk_top', 'mockup_-2.png', 'poster.svg'],
      ['desk_top-2', '_COM1.png', 'narrow.html'],
    ])
  })

  it('puts each board on a named page at its own size and can draw just one board', () => {
    const html = boardPrint(target, read.boards)
    expect(html).toContain('@page board0 { size: 1440px 900px; margin: 0; }')
    expect(html).toContain('@page board1 { size: 420px 640px; margin: 0; }')
    expect(html).toContain('@page board2 { size: 390px 844px; margin: 0; }')
    expect(html?.match(/<section /g)).toHaveLength(3)
    expect(html).toContain('break-before: page')
    expect(html).toContain('/v3/dark%20%26%20light.html')
    expect(html).toContain('<img ')
    expect(boardPrint(target, read.boards, 1)?.match(/<section /g)).toHaveLength(1)
    expect(boardPrint(target, read.boards, 3)).toBeNull()
  })
})

describe('downloading one board', () => {
  it('offers PNG, JPG and PDF, and an SVG board as its own file too', () => {
    expect(boardFormats('directions/phone.html')).toEqual(['png', 'jpg', 'pdf'])
    expect(boardFormats('receipt/stamp.png')).toEqual(['png', 'jpg', 'pdf'])
    expect(boardFormats('marks/Mark.SVG')).toEqual(['png', 'jpg', 'pdf', 'svg'])
    expect(sized('png') && sized('jpg')).toBe(true)
    expect(sized('pdf') || sized('svg')).toBe(false)
  })

  it('draws at exactly the pixels of each scale, as far as the drawing window holds', () => {
    const screen = { width: 440, height: 956 }
    expect(BOARD_SCALES.map((scale) => pixelsOf(screen, scale))).toEqual([
      { width: 440, height: 956 },
      { width: 880, height: 1912 },
      { width: 1320, height: 2868 },
    ])
    expect(BOARD_SCALES.every((scale) => drawsAt(screen, scale))).toBe(true)
    expect(drawsAt({ width: 6000, height: 4000 }, 2)).toBe(true)
    expect(drawsAt({ width: 6000, height: 4000 }, 3)).toBe(false)
    expect(drawsAt({ width: 1440, height: 9000 }, 2)).toBe(false)
  })

  it('names the file by the board, with its scale where it is drawn larger', () => {
    expect(boardFileName('Home', 'png', 1)).toBe('Home')
    expect(boardFileName('Home', 'png', 3)).toBe('Home@3x')
    expect(boardFileName('Home', 'jpg', 2)).toBe('Home@2x')
    expect(boardFileName('Home', 'pdf', 1)).toBe('Home')
  })

  it('takes from the ground only a board, a format and a scale it offers', () => {
    expect(groundDownloadOf({ page: 1, board: 0, format: 'jpg', scale: 3 })).toEqual({ page: 1, board: 0, format: 'jpg', scale: 3 })
    for (const asked of [
      null,
      { page: 0, board: 0, format: 'gif', scale: 1 },
      { page: 0, board: 0, format: 'png', scale: 4 },
      { page: 0, board: 0, format: 'png', scale: 1.5 },
      { page: -1, board: 0, format: 'png', scale: 1 },
      { page: 0, board: '0', format: 'png', scale: 1 },
    ])
      expect(groundDownloadOf(asked), JSON.stringify(asked)).toBeNull()
  })
})
