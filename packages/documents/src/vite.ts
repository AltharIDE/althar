/*
 * What a build that ships the readers is given: `plugins: [documents()]`. It leaves out the engines' code for editing
 * together and for reading without an editor, which a viewer never asks for, and keeps PDF.js' decoders under the names
 * PDF.js imports them by.
 */

/** The part of a Vite plugin this is, so the package needs none of Vite's types. */
interface Plugin {
  readonly name: string
  readonly enforce?: 'pre'
  readonly config?: () => object
  readonly transform?: (code: string, id: string) => { readonly code: string; readonly map: null } | null
}

const ENGINE = /[\\/]@betteroffice[\\/](?:docx|xlsx|pptx)[\\/]dist[\\/]/

/**
 * The engines' files a viewer never loads, as their code names them: the leaner builds and the parse and query ones for
 * code that doesn't lay out, the checks before opening (ours is `officePackage`), and their own workers for editing.
 */
const UNUSED =
  /new URL\("\.\/((?:generated\/(?:parse|query|preflight)\/[\w.]+|generated\/\w+_lean_bg\.wasm|(?:docxWorker|\w+SessionWorker)(?:\.node)?\.mjs))",\s*import\.meta\.url\)/g

/** Code of an engine, with each file it never loads named by an address that isn't one. */
export const withoutUnused = (code: string): string => code.replace(UNUSED, 'new URL("unshipped:$1")')

const leaveOut = (): Plugin => ({
  name: 'althar-documents-unused',
  enforce: 'pre',
  transform: (code, id) => {
    if (!ENGINE.test(id)) return null
    const kept = withoutUnused(code)
    return kept === code ? null : { code: kept, map: null }
  },
})

const DECODER = /pdfjs-dist[\\/]wasm[\\/]/

/** Where an asset goes: PDF.js' decoders in a folder of their own, under their own names. */
export const assetName = (asset: { readonly originalFileNames: ReadonlyArray<string> }): string =>
  asset.originalFileNames.some((name) => DECODER.test(name)) ? 'assets/pdfjs/[name][extname]' : 'assets/[name]-[hash][extname]'

/** The plugins of a build that ships the readers. */
export const documents = (): Array<Plugin> => [
  leaveOut(),
  {
    name: 'althar-documents',
    config: () => ({
      // Each finds its own files beside its code, so it stays in its own module as the app is developed too.
      optimizeDeps: { exclude: ['@betteroffice/docx', '@betteroffice/xlsx', '@betteroffice/pptx', '@betteroffice/fonts', 'pdfjs-dist'] },
      build: { rolldownOptions: { output: { assetFileNames: assetName } } },
      worker: { format: 'es', plugins: () => [leaveOut()] },
    }),
  },
]
