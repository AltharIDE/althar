import { readFile } from 'node:fs/promises'
import { extname, join } from 'node:path'

import { VIEWER_SCHEME } from './fileAddress'

/*
 * The viewer's own code and what it loads (its WebAssembly, its fonts, its
 * character maps), from the window's bundle, at an address of Althar's own.
 * A worker started from a `file:` page's own files has no policy of the
 * page's, and could reach the network; one started from a `blob:` has the
 * page's whole policy, so a file it reads can make it contact nobody. Its
 * code can't be imported from `file:` there, so it is served here: only
 * files of the bundle's assets, by name.
 */

const TYPES: Readonly<Record<string, string>> = {
  '.js': 'text/javascript',
  '.mjs': 'text/javascript',
  '.wasm': 'application/wasm',
  '.json': 'application/json',
  '.ttf': 'font/ttf',
  '.otf': 'font/otf',
  '.woff2': 'font/woff2',
}

/** A file's path under the bundle's assets, as an address names it: names and folders alone, none that climbs. */
const assetOf = (url: string): string | null => {
  let parsed: URL
  try {
    parsed = new URL(url)
  } catch {
    return null
  }
  if (parsed.protocol !== `${VIEWER_SCHEME}:` || parsed.host !== 'app') return null
  const path = parsed.pathname.slice(1)
  return /^(?:[\w-][\w.-]*\/)*[\w-][\w.-]*$/.test(path) ? path : null
}

/** Answers the viewer's code, from the window's bundle at `assets`. */
export const serveViewerCode =
  (assets: string) =>
  async (request: Request): Promise<Response> => {
    const path = assetOf(request.url)
    const bytes = path === null ? null : await readFile(join(assets, path)).catch(() => null)
    if (path === null || bytes === null) return new Response(null, { status: 404 })
    return new Response(new Uint8Array(bytes), {
      headers: {
        'content-type': TYPES[extname(path)] ?? 'application/octet-stream',
        'x-content-type-options': 'nosniff',
        // A bundle's files are named by what they hold, but for the few a library asks for by name.
        'cache-control': 'no-cache',
        'access-control-allow-origin': '*',
      },
    })
  }
