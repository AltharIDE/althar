import { randomBytes } from 'node:crypto'
import { createServer, type Server } from 'node:http'
import type { AddressInfo } from 'node:net'

import {
  BOARDS_ENTRY,
  type CanvasBoard,
  type CanvasBoards,
  canvasKindOf,
  canvasMediaTypeOf,
  isFileEntry,
  readBoards,
} from '@althar/contracts'
import { Effect } from 'effect'

import type { CopyFile } from '../../coordinator/canvases/canvasFiles'
import type { Shot } from '../instance/config'
import { VIEWPORT } from './screenshots'

/*
 * What an agent sees of a canvas it draws (ADR-104), without a browser of its
 * own: a board, or an HTML canvas's page, drawn by Althar's own screenshot
 * window, headless, at the board's size. Its files, a copy in the agent's
 * folder as it stands or a published version, are served for that one picture
 * on this computer's loopback, under a path no one can guess, with Althar's
 * tokens at `.althar/tokens.css` as the canvas view serves them, and the
 * server closes once the picture is taken. Nothing for the agent to start or
 * stop, and no window opens.
 */

/**
 * The largest picture a look gives back: a board larger than this is still laid out at its own size, as the person sees it,
 * and its picture scaled down to fit, whole.
 */
export const LOOK_FIT = { width: 3840, height: 8000 } as const

/** What a look draws: a file of the canvas at a size, and what to say of it. */
export interface Drawn {
  readonly file: string
  readonly width: number
  readonly height: number
  readonly fullPage: boolean
  /** The board drawn, where it is a canvas of boards: its page and name. */
  readonly board: { readonly page: string; readonly name: string } | null
  /** The boards it could draw instead, in words, or null where it isn't a canvas of boards. */
  readonly others: string | null
}

const boardList = (boards: CanvasBoards) =>
  boards.pages
    .map((page) => `${page.name}: ${page.boards.map((board) => `${board.name} (${board.width}×${board.height})`).join(', ')}`)
    .join('; ')

/**
 * Which file of a canvas a look draws and at what size, from what the agent
 * asked: a board of a canvas of boards (by its name, and its page's where two
 * pages have one by that name; the first board where it names none), else the
 * entry or the file asked, at the size asked or the screenshot's own. Words
 * for the agent where it can't.
 */
export const drawnOf = (
  files: ReadonlyArray<CopyFile>,
  entry: string | null,
  asked: {
    readonly page: string | null
    readonly board: string | null
    readonly file: string | null
    readonly width: number | null
    readonly height: number | null
    readonly fullPage: boolean
  },
): Drawn | string => {
  const paths = new Set(files.map((file) => file.path))
  const first = entry ?? (paths.has(BOARDS_ENTRY) ? BOARDS_ENTRY : null)
  // At its own size, as the person sees it, however large: the picture is fitted after (LOOK_FIT).
  const sized = (file: string, width: number, height: number, board: Drawn['board'], others: string | null): Drawn => ({
    file,
    width,
    height,
    fullPage: asked.fullPage,
    board,
    others,
  })
  if (asked.file !== null) {
    if (!paths.has(asked.file)) return `${asked.file} isn’t in the canvas.`
    return sized(asked.file, asked.width ?? VIEWPORT.width, asked.height ?? VIEWPORT.height, null, null)
  }
  if (first === null)
    return 'Say which file to draw, with file, such as index.html: the canvas has no canvas.json, index.html or entry to go by.'
  if (canvasKindOf(first) === 'boards') {
    const words = files.find((file) => file.path === first)
    const read = readBoards(new TextDecoder().decode(words?.bytes ?? new Uint8Array()), (path) => paths.has(path))
    if (!read.ok) return `${first} can’t be drawn: ${read.why}`
    const all = read.boards.pages.flatMap((page) => page.boards.map((board) => ({ page: page.name, board })))
    const inPage = asked.page === null ? all : all.filter((one) => one.page === asked.page)
    if (asked.page !== null && inPage.length === 0)
      return `No page is called ${asked.page}. Its pages and boards: ${boardList(read.boards)}.`
    const named = asked.board === null ? inPage.slice(0, 1) : inPage.filter((one) => one.board.name === asked.board)
    if (named.length === 0)
      return `No board is called ${asked.board ?? ''}${asked.page === null ? '' : ` on ${asked.page}`}. Its pages and boards: ${boardList(read.boards)}.`
    if (named.length > 1)
      return `${named.length} pages have a board called ${asked.board ?? ''}: say which with page. Its pages and boards: ${boardList(read.boards)}.`
    const [{ page, board }] = named as [{ page: string; board: CanvasBoard }]
    return sized(board.file, asked.width ?? board.width, asked.height ?? board.height, { page, name: board.name }, boardList(read.boards))
  }
  const kind = canvasKindOf(first)
  if (kind === 'markdown' || kind === 'mermaid')
    return `${first} is ${kind === 'markdown' ? 'Markdown' : 'a Mermaid diagram'}, which Althar's window draws itself; read its words instead, or name an .html, .svg or picture file of the canvas with file.`
  if (!paths.has(first)) return `${first} isn’t in the canvas.`
  if (isFileEntry(first))
    return `Althar's window shows ${first} in a viewer of its own, which canvas_look doesn't draw; read the file itself, or name an .html, .svg or picture file of the canvas with file.`
  return sized(first, asked.width ?? VIEWPORT.width, asked.height ?? VIEWPORT.height, null, null)
}

/** Where Althar's tokens are, as the canvas view serves them (apps/desktop, serve.ts). */
const TOKENS = '.althar/tokens.css'

/** A path asked of the server, under its secret, as a path in the canvas, decoded; null where it is none or climbs out. */
export const pathAsked = (url: string, secret: string): string | null => {
  const path = (url.split(/[?#]/)[0] ?? '').replace(/^\/+/, '')
  if (path !== secret && !path.startsWith(`${secret}/`)) return null
  let inside: string
  try {
    inside = decodeURIComponent(path.slice(secret.length + 1))
  } catch {
    return null
  }
  if (inside.split('/').some((part) => part === '..')) return null
  return inside
}

/**
 * The file a path names, as the canvas view resolves it (apps/desktop, serve.ts `fileIn`): the entry for the canvas's root,
 * the file itself, else a folder's index, with or without its slash.
 */
export const fileAt = (paths: ReadonlySet<string>, path: string, entry: string | null): string | null => {
  if (path === '') return entry !== null && paths.has(entry) ? entry : null
  if (paths.has(path)) return path
  const index = `${path.endsWith('/') ? path : `${path}/`}index.html`
  return paths.has(index) ? index : null
}

/**
 * Serves a canvas's files on this computer's loopback for as long as the
 * scope is open, under a secret path, and gives the address of one of them:
 * only GET and HEAD, only the files given and Althar's tokens, each with its
 * type, never cached.
 */
export const serving = (files: ReadonlyArray<CopyFile>, entry: string | null, tokens: string | null) =>
  Effect.acquireRelease(
    Effect.callback<{ server: Server; base: string }, string>((resume) => {
      const secret = randomBytes(16).toString('hex')
      const byPath = new Map(files.map((file) => [file.path, file.bytes]))
      const paths = new Set(byPath.keys())
      const server = createServer((request, response) => {
        const asked = request.method === 'GET' || request.method === 'HEAD' ? pathAsked(request.url ?? '', secret) : null
        const tokensAsked = asked === TOKENS && tokens !== null
        const path = asked === null || tokensAsked ? null : fileAt(paths, asked, entry)
        const bytes = tokensAsked ? new TextEncoder().encode(tokens) : path === null ? undefined : byPath.get(path)
        if (bytes === undefined) {
          response.writeHead(404, { 'cache-control': 'no-store' }).end()
          return
        }
        response.writeHead(200, {
          'content-type': path === null ? 'text/css; charset=utf-8' : canvasMediaTypeOf(path),
          'content-length': String(bytes.length),
          'cache-control': 'no-store',
          'x-content-type-options': 'nosniff',
        })
        response.end(request.method === 'HEAD' ? undefined : bytes)
      })
      server.once('error', (error) => resume(Effect.fail(`Althar couldn’t serve the canvas to draw it: ${error.message}`)))
      server.listen(0, '127.0.0.1', () => {
        const { port } = server.address() as AddressInfo
        resume(Effect.succeed({ server, base: `http://127.0.0.1:${port}/${secret}/` }))
      })
    }),
    ({ server }) =>
      Effect.callback<void>((resume) => {
        server.closeAllConnections()
        server.close(() => resume(Effect.void))
      }),
  )

/** The shot of a drawn file at an address the server gives. */
export const shotFor = (base: string, drawn: Drawn): Shot => ({
  url: `${base}${drawn.file.split('/').map(encodeURIComponent).join('/')}`,
  width: drawn.width,
  height: drawn.height,
  fullPage: drawn.fullPage,
  selector: null,
  origins: [],
  canvas: true,
  fit: LOOK_FIT,
})
