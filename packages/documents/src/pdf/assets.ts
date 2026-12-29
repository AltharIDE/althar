import { addressed } from '../worker/start'

/*
 * What PDF.js reads as a file needs it: maps of characters for Chinese, Japanese and Korean, the fourteen fonts every
 * PDF reader has, and its decoders. Each ships with the app and is read from there, never from a server. Vite reads
 * each call as it stands, so its options are written out in every one. None is inlined: the page may read no data address.
 */
const CMAPS = import.meta.glob<string>('../../node_modules/pdfjs-dist/cmaps/*.bcmap', {
  query: '?url&no-inline',
  import: 'default',
  eager: true,
})
const FONTS = import.meta.glob<string>('../../node_modules/pdfjs-dist/standard_fonts/*.{pfb,ttf}', {
  query: '?url&no-inline',
  import: 'default',
  eager: true,
})
// Without QuickJS, which runs the scripts inside a PDF.
const DECODERS = import.meta.glob<string>(
  ['../../node_modules/pdfjs-dist/wasm/*.{wasm,js}', '!../../node_modules/pdfjs-dist/wasm/quickjs*'],
  { query: '?url&no-inline', import: 'default', eager: true },
)

const byName = (files: Record<string, string>) => new Map(Object.entries(files).map(([path, url]) => [path.split('/').pop() ?? path, url]))

const ASSETS: Record<string, ReadonlyMap<string, string>> = {
  cMapUrl: byName(CMAPS),
  standardFontDataUrl: byName(FONTS),
  wasmUrl: byName(DECODERS),
}

/** Where a decoder that PDF.js imports by name is: the folder all of them are in, kept under their own names. */
export const decodersAt = (): string => {
  const url = ASSETS['wasmUrl']?.get('openjpeg_nowasm_fallback.js')
  return url === undefined ? '' : new URL('.', addressed(url)).href
}

/** Reads one of them, as PDF.js asks for it: by its kind and its name. */
export class ShippedAssets {
  async fetch({ kind, filename }: { readonly kind: string; readonly filename: string }): Promise<Uint8Array> {
    const url = ASSETS[kind]?.get(filename)
    if (url === undefined) throw new Error(`PDF.js asked for ${filename}, which Althar doesn’t ship.`)
    const response = await fetch(addressed(url))
    if (!response.ok) throw new Error(`${filename} didn’t load.`)
    return new Uint8Array(await response.arrayBuffer())
  }
}
