import { assert, describe, it } from '@effect/vitest'

import { drawnOf, pathAsked } from '../src/canvasPreview'
import { canvasesFolderOf } from '../src/sessionBriefs'

/*
 * What canvas_preview draws of a canvas (canvasPreview.ts): which file, at
 * what size, and which paths its one-picture server answers.
 */

const bytes = (words: string) => new TextEncoder().encode(words)
const boards = (pages: unknown) => ({ path: 'canvas.json', bytes: bytes(JSON.stringify({ pages })) })
/** Why it can't, where it can't: else nothing. */
const why = (drawn: ReturnType<typeof drawnOf>) => (typeof drawn === 'string' ? drawn : '')
const NONE = { page: null, board: null, file: null, width: null, height: null, fullPage: false }

describe('a canvas preview', () => {
  const files = [
    boards([
      { name: 'Home', boards: [{ name: 'Phone', file: 'home/phone.html', width: 390, height: 844 }] },
      {
        name: 'Store',
        boards: [
          { name: 'Phone', file: 'store/phone.html', width: 390, height: 3000 },
          { name: 'Wall', file: 'store/wall.png', width: 6000, height: 900 },
        ],
      },
    ]),
    { path: 'home/phone.html', bytes: bytes('<h1>Home</h1>') },
    { path: 'store/phone.html', bytes: bytes('<h1>Store</h1>') },
    { path: 'store/wall.png', bytes: bytes('png') },
    { path: 'index.html', bytes: bytes('<h1>Index</h1>') },
  ]

  it('draws a board at its own size: the first where none is named, by page where two share a name', () => {
    assert.deepInclude(drawnOf(files, 'canvas.json', NONE), { file: 'home/phone.html', width: 390, height: 844, fullPage: false })
    assert.include(why(drawnOf(files, 'canvas.json', { ...NONE, board: 'Phone' })), 'say which with page')
    assert.deepInclude(drawnOf(files, 'canvas.json', { ...NONE, board: 'Phone', page: 'Store' }), {
      file: 'store/phone.html',
      // Taller than the window draws: taken whole.
      height: 2160,
      fullPage: true,
      board: { page: 'Store', name: 'Phone' },
    })
    // Wider than the window draws: at its widest.
    assert.deepInclude(drawnOf(files, 'canvas.json', { ...NONE, board: 'Wall' }), { width: 3840 })
    assert.include(why(drawnOf(files, 'canvas.json', { ...NONE, board: 'Tablet' })), 'Home: Phone (390×844)')
    assert.include(why(drawnOf(files, 'canvas.json', { ...NONE, page: 'Settings' })), 'No page is called Settings')
  })

  it('draws a file named instead, or an HTML entry, at the size asked; never Markdown', () => {
    assert.deepInclude(drawnOf(files, 'canvas.json', { ...NONE, file: 'index.html', width: 800, height: 600 }), {
      file: 'index.html',
      width: 800,
      height: 600,
      board: null,
    })
    assert.include(why(drawnOf(files, 'canvas.json', { ...NONE, file: 'nope.html' })), 'isn’t in the canvas')
    assert.deepInclude(drawnOf(files, 'index.html', NONE), { file: 'index.html', width: 1280, height: 800 })
    assert.include(why(drawnOf([{ path: 'README.md', bytes: bytes('# Hi') }], 'README.md', NONE)), 'read its words')
    assert.include(why(drawnOf([{ path: 'a.html', bytes: bytes('') }], null, NONE)), 'Say which file to draw')
  })

  it('answers only paths under its secret, with a folder’s index, never one that climbs out', () => {
    assert.strictEqual(pathAsked('/abc/home/phone.html?x=1', 'abc'), 'home/phone.html')
    assert.strictEqual(pathAsked('/abc/', 'abc'), 'index.html')
    assert.strictEqual(pathAsked('/abc/home%20page/a.html', 'abc'), 'home page/a.html')
    assert.isNull(pathAsked('/other/index.html', 'abc'))
    assert.isNull(pathAsked('/abc/../secret', 'abc'))
    assert.isNull(pathAsked('/abc/%2e%2e/secret', 'abc'))
    assert.isNull(pathAsked('/abc/%E0%A4%A', 'abc'))
  })
})

describe('where an artifact’s chat writes its canvases', () => {
  const copy = (worktree: string, within: string | null = null) => ({ worktree, within }) as never

  it('is the folder canvas_publish reads: its one copy’s, or the one holding several, never a copy inside it', () => {
    assert.strictEqual(canvasesFolderOf({ cwd: '/t/app/web', repositories: [copy('/t/app', 'web')] }), '/t/app/.althar/canvases')
    assert.strictEqual(canvasesFolderOf({ cwd: '/t', repositories: [copy('/t/althar'), copy('/t/althar-mobile')] }), '/t/.althar/canvases')
    assert.strictEqual(canvasesFolderOf({ cwd: '/t', repositories: [] }), '/t/.althar/canvases')
  })
})
