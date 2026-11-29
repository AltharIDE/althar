import { join } from 'node:path'

import react from '@vitejs/plugin-react'
import { defineConfig, type Plugin } from 'vite-plus'

/*
 * The Tasks-beside-Artifacts lab (README.md): the project's views renamed and
 * reordered, and a mark for an artifact that finished something you haven't
 * opened. The whole desktop app (its router, tabs and screens) on made-up
 * data with no runtime. The project's view and the Artifacts view take the
 * kit from the lab (kit.ts), where the project's header and the Artifacts
 * screen are the lab's copies of the kit's own, changed; a task's and a
 * project's header take the lab's Segmented, whose dots morph as they come
 * and go. Everything else is the app's.
 */

const here = import.meta.dirname
const renderer = join(here, '../../src/renderer')
const kit = join(here, '../../../../packages/ui/src')

/** Which import, from which of the app's files, is the lab's. */
const SEAMS: ReadonlyArray<{ readonly importer: string; readonly source: string; readonly to: string }> = [
  { importer: join(renderer, 'features/project/ProjectView.tsx'), source: '@althar/ui', to: join(here, 'kit.ts') },
  { importer: join(renderer, 'features/canvases/ArtifactsView.tsx'), source: '@althar/ui', to: join(here, 'kit.ts') },
  {
    importer: join(kit, 'chrome/TaskHeader/TaskHeader.tsx'),
    source: '../../primitives/Segmented/Segmented',
    to: join(here, 'seams/Segmented.tsx'),
  },
]

const seam = (): Plugin => ({
  name: 'tasks-artifacts-lab:seam',
  enforce: 'pre',
  resolveId(source, importer) {
    if (importer === undefined) return null
    const from = importer.split('?')[0] ?? ''
    return SEAMS.find((one) => one.importer === from && one.source === source)?.to ?? null
  },
})

export default defineConfig({
  root: here,
  plugins: [seam(), react()],
  css: { modules: { localsConvention: 'camelCaseOnly', generateScopedName: '[name]__[local]__[hash:base64:4]' } },
  // The fixtures the tests share make their client with Vitest's spies; on a page, a spy is the function it wraps.
  resolve: { alias: { vitest: join(here, 'vitest.ts'), '@althar/testing': join(here, 'testing.ts') } },
  server: { port: 6241, strictPort: true },
})
