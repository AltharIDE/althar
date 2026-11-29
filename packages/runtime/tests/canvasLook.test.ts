import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'

import { drawnOf, fileAt, pathAsked } from '../src/canvasLook'
import { canvasesFolderOf } from '../src/sessionBriefs'

/*
 * What canvas_look draws of a canvas (canvasLook.ts): which file, at
 * what size, and which paths its one-picture server answers.
 */

const bytes = (words: string) => new TextEncoder().encode(words)
const boards = (pages: unknown) => ({ path: 'canvas.json', bytes: bytes(JSON.stringify({ pages })) })
/** Why it can't, where it can't: else nothing. */
const why = (drawn: ReturnType<typeof drawnOf>) => (typeof drawn === 'string' ? drawn : '')
const NONE = { page: null, board: null, file: null, width: null, height: null, fullPage: false }

describe('a look at a canvas', () => {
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
    // A board larger than a picture should be keeps its own layout size: its picture is fitted after (screenshots.ts).
    assert.deepInclude(drawnOf(files, 'canvas.json', { ...NONE, board: 'Phone', page: 'Store' }), {
      file: 'store/phone.html',
      width: 390,
      height: 3000,
      fullPage: false,
      board: { page: 'Store', name: 'Phone' },
    })
    assert.deepInclude(drawnOf(files, 'canvas.json', { ...NONE, board: 'Wall' }), { width: 6000, height: 900 })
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

  it('answers only paths under its secret, never one that climbs out', () => {
    assert.strictEqual(pathAsked('/abc/home/phone.html?x=1', 'abc'), 'home/phone.html')
    assert.strictEqual(pathAsked('/abc/', 'abc'), '')
    assert.strictEqual(pathAsked('/abc', 'abc'), '')
    assert.strictEqual(pathAsked('/abc/home%20page/a.html', 'abc'), 'home page/a.html')
    assert.isNull(pathAsked('/other/index.html', 'abc'))
    assert.isNull(pathAsked('/abcd/index.html', 'abc'))
    assert.isNull(pathAsked('/abc/../secret', 'abc'))
    assert.isNull(pathAsked('/abc/%2e%2e/secret', 'abc'))
    assert.isNull(pathAsked('/abc/%E0%A4%A', 'abc'))
  })

  it('resolves a path as the canvas view does: the entry at the root, the file, else a folder’s index with or without its slash', () => {
    const paths = new Set(['canvas.json', 'home/index.html', 'home/phone.html'])
    assert.strictEqual(fileAt(paths, '', 'canvas.json'), 'canvas.json')
    assert.strictEqual(fileAt(paths, 'home/phone.html', null), 'home/phone.html')
    assert.strictEqual(fileAt(paths, 'home', null), 'home/index.html')
    assert.strictEqual(fileAt(paths, 'home/', null), 'home/index.html')
    assert.isNull(fileAt(paths, 'store', null))
    assert.isNull(fileAt(paths, '', null))
  })
})

describe('where an artifact’s chat writes its canvases', () => {
  const copy = (worktree: string, within: string | null = null) => ({ worktree, within }) as never

  it('is the folder canvas_publish reads: its one copy’s, or the one holding several, never a copy inside it', () => {
    assert.strictEqual(
      canvasesFolderOf({ cwd: '/t/app/web', repositories: [copy('/t/app', 'web')] }),
      join('/t/app', '.althar', 'canvases'),
    )
    assert.strictEqual(
      canvasesFolderOf({ cwd: '/t', repositories: [copy('/t/althar'), copy('/t/althar-mobile')] }),
      join('/t', '.althar', 'canvases'),
    )
    assert.strictEqual(canvasesFolderOf({ cwd: '/t', repositories: [] }), join('/t', '.althar', 'canvases'))
  })
})
