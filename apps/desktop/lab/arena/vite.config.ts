import { join } from 'node:path'

import react from '@vitejs/plugin-react'
import { defineConfig, type Plugin } from 'vite-plus'

/*
 * The design arena lab (README.md): the whole desktop app on made-up data
 * with no runtime. A few import seams hand the app the arena where each
 * direction puts it (seams/); everything else is the app's and the kit's.
 */

const here = import.meta.dirname
const renderer = join(here, '../../src/renderer')

/** Which import, from which of the app's files, is the lab's. */
const SEAMS: ReadonlyArray<{ readonly importer: string; readonly source: string; readonly to: string }> = [
  // A: the round as an item of the chat, and its two takes open beside it.
  {
    importer: 'shared/thread/ThreadBlocks.tsx',
    source: '../../features/canvases/ArtifactInThread',
    to: 'seams/ArtifactInThread.tsx',
  },
  { importer: 'shared/thread/ThreadHost.tsx', source: '../../features/canvases/CanvasHost', to: 'seams/CanvasBeside.tsx' },
  // B: the artifact's room, two at once. B and D: a page canvas drawn in the window, and what D puts on it.
  { importer: 'features/canvases/ArtifactsView.tsx', source: './ArtifactRoom', to: 'seams/ArtifactRoom.tsx' },
  { importer: 'features/canvases/CanvasHost.tsx', source: '@althar/ui/thread', to: 'seams/CanvasPagePlace.tsx' },
  // C: the plan's card with two leads, and the task's screen while both are at it.
  { importer: 'features/project/Card.tsx', source: '@althar/ui/coordinator', to: 'seams/TaskLaunch.tsx' },
  { importer: 'features/tabs/KeptScreens.tsx', source: '../task/TaskScreen', to: 'seams/TaskScreen.tsx' },
]

const seam = (): Plugin => ({
  name: 'arena-lab:seam',
  enforce: 'pre',
  resolveId(source, importer) {
    if (importer === undefined) return null
    const from = importer.split('?')[0] ?? ''
    const found = SEAMS.find((one) => join(renderer, one.importer) === from && one.source === source)
    return found === undefined ? null : join(here, found.to)
  },
})

export default defineConfig({
  root: here,
  plugins: [seam(), react()],
  css: { modules: { localsConvention: 'camelCaseOnly', generateScopedName: '[name]__[local]__[hash:base64:4]' } },
  // The fixtures the tests share make their client with Vitest's spies; on a page, a spy is the function it wraps.
  resolve: { alias: { vitest: join(here, 'vitest.ts'), '@althar/testing': join(here, 'testing.ts') } },
  server: { port: 6219, strictPort: true },
})
