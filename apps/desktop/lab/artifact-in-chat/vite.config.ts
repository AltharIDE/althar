import { join } from 'node:path'

import react from '@vitejs/plugin-react'
import { defineConfig, type Plugin } from 'vite-plus'

/*
 * The artifact-in-chat lab (README.md): how an artifact shows in the thread
 * that started it, and its room's screen while its chat draws the first
 * version. The whole desktop app (its router, tabs and screens) on made-up
 * data with no runtime. Its seams: the thread's canvas line and the
 * board's card are the lab's where they are the artifact's (kit.ts,
 * wrapped.tsx), the board's lanes keep its chat in Running while it works
 * (seams/lanes.ts), and the room shows the lab's print in its empty pane
 * (seams/ArtifactRoom.tsx). The canvas's place draws the artifact's boards in
 * the browser, where the app lays a view of its own. Everything else is the
 * app's.
 */

const here = import.meta.dirname
const renderer = join(here, '../../src/renderer')
const canvases = join(renderer, 'features/canvases')

/** Which import, from which of the app's files, is the lab's. */
const SEAMS: ReadonlyArray<{ readonly importer: string; readonly source: string; readonly to: string }> = [
  { importer: join(renderer, 'shared/ThreadBlocks.tsx'), source: '@althar/ui', to: join(here, 'kit.ts') },
  { importer: join(canvases, 'CanvasHost.tsx'), source: '@althar/ui', to: join(here, 'kit.ts') },
  { importer: join(canvases, 'ArtifactsView.tsx'), source: './ArtifactRoom', to: join(here, 'seams/ArtifactRoom.tsx') },
  { importer: join(renderer, 'features/board/BoardView.tsx'), source: '@althar/ui', to: join(here, 'kit.ts') },
  { importer: join(renderer, 'features/project/ProjectView.tsx'), source: '../board/lanes', to: join(here, 'seams/lanes.ts') },
]

const seam = (): Plugin => ({
  name: 'artifact-in-chat-lab:seam',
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
  server: { port: 6231, strictPort: true },
})
