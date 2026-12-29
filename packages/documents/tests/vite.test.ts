import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vite-plus/test'

import { assetName, documents, licences, withoutUnused } from '../src/vite'

const [leavesOut, settles] = documents()
const transform = leavesOut!.transform!

const engine = (name: string) => join(import.meta.dirname, '..', 'node_modules', '@betteroffice', name)

describe('what a build leaves out of the engines', () => {
  it('is what a viewer never loads, as each engine names it', () => {
    const kept = 'new URL("./generated/edit/docx_edit_bg.wasm", import.meta.url)'
    const code = `const a = new URL("./generated/parse/docx_parse_bg.wasm", import.meta.url), b = ${kept}`
    expect(withoutUnused(code)).toBe(`const a = new URL("unshipped:generated/parse/docx_parse_bg.wasm"), b = ${kept}`)
    expect(withoutUnused('new URL("./xlsxSessionWorker.mjs", import.meta.url)')).toBe('new URL("unshipped:xlsxSessionWorker.mjs")')
  })

  it.each([
    ['docx', ['edit/docx_edit_bg.wasm', 'opc/ooxml_opc_bg.wasm']],
    ['xlsx', ['xlsx_wasm_bg.wasm']],
    ['pptx', ['metafile_svg_wasm_bg.wasm', 'pptx_wasm_bg.wasm']],
  ])('is all but the engine of %s as it ships', (name, engines) => {
    const folder = join(engine(name), 'dist')
    const codes = readdirSync(folder)
      .filter((file) => /\.m?js$/.test(file))
      .map((file) => ({ id: join(folder, file), code: readFileSync(join(folder, file), 'utf8') }))
    const shipped = codes.flatMap(({ code, id }) =>
      [...(transform(code, id)?.code ?? code).matchAll(/new URL\("\.\/([^"]+\.(?:wasm|mjs))",\s*import\.meta\.url\)/g)].map(
        ([, file = '']) => file,
      ),
    )
    expect([...new Set(shipped)].toSorted()).toEqual(engines.map((file) => `generated/${file}`))
  })

  it('touches no other code', () => {
    const code = 'new URL("./docxWorker.mjs", import.meta.url)'
    expect(transform(code, '/app/src/main.ts')).toBeNull()
    expect(transform('const a = 1', '/node_modules/@betteroffice/docx/dist/core.mjs')).toBeNull()
    expect(transform(code, String.raw`C:\app\node_modules\@betteroffice\docx\dist\core.mjs`)?.code).toBe(
      'new URL("unshipped:docxWorker.mjs")',
    )
  })
})

describe("what a build is told of the engines' files", () => {
  it('keeps the decoders under the names PDF.js imports them by, and the rest by what they hold', () => {
    expect(assetName({ originalFileNames: ['../node_modules/pdfjs-dist/wasm/openjpeg.wasm'] })).toBe('assets/pdfjs/[name][extname]')
    expect(assetName({ originalFileNames: ['../node_modules/pdfjs-dist/cmaps/H.bcmap'] })).toBe('assets/[name]-[hash][extname]')
  })

  it('leaves each engine in its own module, and the workers without what is unused too', () => {
    const config = settles!.config!() as {
      readonly optimizeDeps: { readonly exclude: ReadonlyArray<string> }
      readonly worker: { readonly format: string; readonly plugins: () => ReadonlyArray<{ readonly name: string }> }
    }
    expect(config.optimizeDeps.exclude).toContain('pdfjs-dist')
    expect(config.worker.format).toBe('es')
    expect(config.worker.plugins().map(({ name }) => name)).toEqual([leavesOut!.name])
  })
})

describe('the licences of what ships', () => {
  it("are the engines', each face's, the decoders' and those of the code adapted from others, each once", () => {
    const all = licences()
    for (const name of [
      '@betteroffice/docx/LICENSE',
      '@betteroffice/fonts/LICENSES/OFL-Carlito.txt',
      '@betteroffice/fonts/LICENSES/MIT-wuff.txt',
      'pdfjs-dist/LICENSE',
      'pdfjs-dist/wasm/LICENSE_OPENJPEG',
      'pdfjs-dist/standard_fonts/LICENSE_FOXIT',
      't3code.txt',
      'opencode.txt',
    ])
      expect(all).toContain(`${name}\n`)
    const texts = all.split(`\n${'-'.repeat(80)}\n\n`).map((one) => one.slice(one.indexOf('\n\n')))
    expect(new Set(texts).size).toBe(texts.length)
  })

  it('go out with the build, in one file', () => {
    const files: Array<{ readonly fileName: string; readonly source: string }> = []
    settles!.generateBundle!.call({ emitFile: (file) => files.push(file) })
    expect(files).toEqual([{ type: 'asset', fileName: 'assets/documents-licences.txt', source: licences() }])
  })
})
