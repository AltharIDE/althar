import { join } from 'node:path'

import react from '@vitejs/plugin-react'
import { defineConfig, type Plugin } from 'vite-plus'

/*
 * The Christmas icons lab (README.md). Its page compares directions for the Christmas set; its frames are the
 * desktop app's own window, whole, on made-up data, open on Settings › Appearance, with two seams in the source as it
 * is served: Settings offers the direction's icons in place of the six on main, and the main process's list of icons
 * knows theirs, so a chosen one shows in the Dock rather than falling back to Cobalt. A seam names the words it
 * replaces, and fails loudly where they've gone.
 */

const here = import.meta.dirname
const desktop = join(here, '../..')

const SEAMS: ReadonlyArray<{ readonly file: string; readonly swaps: ReadonlyArray<readonly [string, string]>; readonly prepend?: string }> =
  [
    {
      file: join(desktop, 'src/renderer/shared/window/appIcons.ts'),
      prepend: "import { labChoices } from '@lab/settingsIcons'\n",
      swaps: [
        [
          'export const appIcons = (now: Date = new Date()): ReadonlyArray<AppIconChoice> => all.filter(',
          'export const appIcons = (now: Date = new Date()): ReadonlyArray<AppIconChoice> => labChoices(all).filter(',
        ],
      ],
    },
    {
      file: join(desktop, 'src/main/system/appIcons.ts'),
      swaps: [
        ["typeof value === 'string' && (APP_ICONS as ReadonlyArray<string>).includes(value)", "typeof value === 'string' && value !== ''"],
      ],
    },
  ]

const seam = (): Plugin => ({
  name: 'christmas-icons-lab:seam',
  enforce: 'pre',
  transform(code, id) {
    const one = SEAMS.find((each) => each.file === id.split('?')[0])
    if (one === undefined) return null
    let out = (one.prepend ?? '') + code
    for (const [from, to] of one.swaps) {
      if (!out.includes(from)) throw new Error(`christmas icons lab: "${from}" is no longer in ${one.file}; the seam needs updating`)
      out = out.replace(from, to)
    }
    return out
  },
})

export default defineConfig({
  root: here,
  plugins: [seam(), react()],
  css: { modules: { localsConvention: 'camelCaseOnly', generateScopedName: '[name]__[local]__[hash:base64:4]' } },
  resolve: {
    alias: {
      '@lab': here,
      // The fixtures the tests share make their client with Vitest's spies; on a page, a spy is the function it wraps.
      vitest: join(here, 'vitest.ts'),
      '@althar/testing': join(here, 'testing.ts'),
    },
  },
  server: { port: 6241, strictPort: true, fs: { allow: [join(here, '../../../..')] } },
})
