import { readdirSync, readFileSync } from 'node:fs'
import { join, relative } from 'node:path'

/*
 * What a build that ships the readers is given: `plugins: [documents()]`. It leaves out the engines' code for editing
 * together and for reading without an editor, which a viewer never asks for, keeps PDF.js' decoders under the names
 * PDF.js imports them by, and ships the licences of all of it, the faces' among them, in one file beside it.
 */

/** The part of a Vite plugin this is, so the package needs none of Vite's types. */
interface Plugin {
  readonly name: string
  readonly enforce?: 'pre'
  readonly config?: () => object
  readonly transform?: (code: string, id: string) => { readonly code: string; readonly map: null } | null
  readonly generateBundle?: (this: Emits) => void
}

/** What a build hands a plugin as it writes its files. */
interface Emits {
  readonly emitFile: (file: { readonly type: 'asset'; readonly fileName: string; readonly source: string }) => unknown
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

const PACKAGE = join(import.meta.dirname, '..')
/** What the readers are made of, each with its licences in its own folder. */
const MADE_OF = ['@betteroffice/docx', '@betteroffice/xlsx', '@betteroffice/pptx', '@betteroffice/fonts', 'pdfjs-dist']
const LICENCE = /^(?:LICENSE|OFL)/

/** The licences of what the readers ship, each once, under the files it is the licence of. */
export const licences = (): string => {
  const found = new Map<string, Array<string>>()
  const add = (name: string, path: string) => {
    const text = readFileSync(path, 'utf8').trim()
    found.set(text, [...(found.get(text) ?? []), name])
  }
  for (const name of MADE_OF) {
    const folder = join(PACKAGE, 'node_modules', name)
    for (const entry of readdirSync(folder, { withFileTypes: true, recursive: true })) {
      const path = join(entry.parentPath, entry.name)
      if (entry.isFile() && (LICENCE.test(entry.name) || /[\\/]LICENSES$/.test(entry.parentPath)))
        add(`${name}/${relative(folder, path).replaceAll('\\', '/')}`, path)
    }
  }
  for (const entry of readdirSync(join(PACKAGE, 'credits'))) add(entry, join(PACKAGE, 'credits', entry))
  return [...found].map(([text, names]) => `${names.sort().join('\n')}\n\n${text}\n`).join(`\n${'-'.repeat(80)}\n\n`)
}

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
    generateBundle() {
      this.emitFile({ type: 'asset', fileName: 'assets/documents-licences.txt', source: licences() })
    },
  },
]
