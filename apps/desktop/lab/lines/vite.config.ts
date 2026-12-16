import { join } from 'node:path'

import react from '@vitejs/plugin-react'
import { defineConfig, type Plugin } from 'vite-plus'

/*
 * The system lines lab (README.md): the whole desktop app on made-up data
 * with no runtime. A few import seams hand the app the lab's grouping of the
 * small lines between messages (seams/); everything else is the app's and
 * the kit's.
 */

const here = import.meta.dirname
const renderer = join(here, '../../src/renderer')

/** Which import, from which of the app's files, is the lab's. */
const SEAMS: ReadonlyArray<{ readonly importer: string; readonly source: string; readonly to: string }> = [
  // The coordinator's chat and a task's thread, their blocks grouped as the direction says.
  { importer: 'features/project/ProjectView.tsx', source: '../../shared/thread/LiveBlocks', to: 'seams/LiveBlocks.tsx' },
  { importer: 'features/task/TaskView.tsx', source: './thread/TaskThread', to: 'seams/TaskThread.tsx' },
  // A group's own line, drawn where the app would draw an artifact.
  {
    importer: 'shared/thread/ThreadBlocks.tsx',
    source: '../../features/canvases/ArtifactInThread',
    to: 'seams/ArtifactInThread.tsx',
  },
  // C, D and E: the turn's own header and its work hold what happened while it ran.
  { importer: 'shared/thread/ThreadBlocks.tsx', source: '@althar/ui/thread', to: 'seams/WorkedFor.tsx' },
  { importer: 'features/task/thread/TaskThread.tsx', source: '@althar/ui/thread', to: 'seams/WorkedFor.tsx' },
  // D: what runs now, on the composer's edge.
  { importer: 'features/project/ProjectView.tsx', source: '../../shared/merges/pinnedMerges', to: 'seams/pinnedMerges.tsx' },
  { importer: 'features/task/TaskView.tsx', source: '../../shared/merges/pinnedMerges', to: 'seams/pinnedMerges.tsx' },
]

const seam = (): Plugin => ({
  name: 'lines-lab:seam',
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
  server: { port: 6227, strictPort: true },
})
