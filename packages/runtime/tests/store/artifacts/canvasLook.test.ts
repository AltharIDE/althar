import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'

import { Effect } from 'effect'

import { drawnOf, fileAt, LOOK_FIT, pathAsked, serving, shotFor } from '../../../src/store/artifacts/canvasLook'
import { canvasesFolderOf } from '../../../src/sessions/state'

/*
 * What canvas_look draws of a canvas (store/artifacts/canvasLook.ts): which file, at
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
    // A board larger than a picture should be keeps its own layout size: its picture is fitted after (store/artifacts/screenshots.ts).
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
    assert.include(why(drawnOf([{ path: 'flow.mmd', bytes: bytes('graph LR') }], 'flow.mmd', NONE)), 'a Mermaid diagram')
    assert.include(why(drawnOf([{ path: 'plan.pdf', bytes: bytes('%PDF') }], 'plan.pdf', NONE)), 'read the file itself')
    assert.include(why(drawnOf(files, 'gone.html', NONE)), 'gone.html isn’t in the canvas.')
    assert.include(
      why(drawnOf([{ path: 'canvas.json', bytes: bytes('{') }], null, NONE)),
      'canvas.json can’t be drawn: canvas.json isn’t JSON.',
    )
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

describe('the server a look draws from', () => {
  const files = [
    { path: 'index.html', bytes: bytes('<h1>Index</h1>') },
    { path: 'more/index.html', bytes: bytes('<h1>More</h1>') },
    { path: 'style.css', bytes: bytes('h1 { color: red }') },
  ]
  const answer = async (url: string, method = 'GET') => {
    const response = await fetch(url, { method })
    return { status: response.status, type: response.headers.get('content-type'), body: await response.text() }
  }

  it.live('serves the canvas’s files and Althar’s tokens under its secret, for GET and HEAD alone, and stops with its scope', () =>
    Effect.gen(function* () {
      const base = yield* Effect.scoped(
        Effect.gen(function* () {
          const { base } = yield* serving(files, 'index.html', ':root { --tone: 1 }')
          const at = new URL(base)
          const here = (path: string, method?: string) => Effect.promise(() => answer(new URL(path, base).href, method))
          assert.match(base, /^http:\/\/127\.0\.0\.1:\d+\/[0-9a-f]{32}\/$/)
          // The entry at its root, a file, a folder's index, and the tokens, each with its type.
          assert.deepInclude(yield* here(''), { status: 200, body: '<h1>Index</h1>' })
          assert.deepInclude(yield* here('style.css'), { status: 200, type: 'text/css; charset=utf-8', body: 'h1 { color: red }' })
          assert.deepInclude(yield* here('more'), { status: 200, body: '<h1>More</h1>' })
          assert.deepInclude(yield* here('.althar/tokens.css'), {
            status: 200,
            type: 'text/css; charset=utf-8',
            body: ':root { --tone: 1 }',
          })
          // HEAD says what GET would, with nothing in it.
          assert.deepInclude(yield* here('style.css', 'HEAD'), { status: 200, body: '' })
          // Anything else is nothing: another method, a file it hasn't, another path than its secret's.
          assert.strictEqual((yield* here('style.css', 'POST')).status, 404)
          assert.strictEqual((yield* here('missing.html')).status, 404)
          assert.strictEqual((yield* Effect.promise(() => answer(`${at.origin}/elsewhere/index.html`))).status, 404)
          return base
        }),
      )
      // Its scope closed, nothing answers there.
      const after = yield* Effect.promise(() =>
        fetch(base).then(
          () => 'answered',
          () => 'closed',
        ),
      )
      assert.strictEqual(after, 'closed')
    }),
  )

  it.live('serves no tokens where Althar gives none, and no entry where the canvas names none', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { base } = yield* serving(files, null, null)
        assert.strictEqual((yield* Effect.promise(() => answer(new URL('.althar/tokens.css', base).href))).status, 404)
        assert.strictEqual((yield* Effect.promise(() => answer(base))).status, 404)
      }),
    ),
  )

  it('points the shot at the file drawn, as a canvas’s, fitted', () => {
    const shot = shotFor('http://127.0.0.1:1/s/', {
      file: 'home page/phone.html',
      width: 390,
      height: 844,
      fullPage: true,
      board: null,
      others: null,
    })
    assert.deepStrictEqual(shot, {
      url: 'http://127.0.0.1:1/s/home%20page/phone.html',
      width: 390,
      height: 844,
      fullPage: true,
      selector: null,
      origins: [],
      canvas: true,
      fit: LOOK_FIT,
    })
  })
})
