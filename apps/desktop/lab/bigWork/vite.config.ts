import { join } from 'node:path'

import react from '@vitejs/plugin-react'
import { defineConfig, type Plugin } from 'vite-plus'

/*
 * The big work lab: the whole desktop app (its router, tabs and screens) on
 * made-up data with no runtime, opened on the lead's task of a Rust rewrite
 * that started seventeen tasks. A few seams in the task's screen as it is
 * served give the lead's task a face of the lab's (A's Tasks, C's Plan) and
 * put B's crew over its composer; each direction draws its own (README.md).
 */

const here = import.meta.dirname
const taskView = join(here, '../../src/renderer/features/task/TaskView.tsx')

/** A file's text, changed where it says: each seam names the words it replaces, and fails loudly where they've gone. */
const SEAMS: ReadonlyArray<{ readonly file: string; readonly swaps: ReadonlyArray<readonly [string, string]> }> = [
  {
    file: taskView,
    swaps: [
      [
        "import { GraphFace } from './graph/GraphFace'",
        "import { GraphFace } from './graph/GraphFace'\nimport { LabFace, labFaces, labFaceName, labComposer, labHasFace } from '@lab-big-work'",
      ],
      // The lead's task gets a face of the lab's, after its own, with its name and key.
      [
        "faces={(hasGraph ? (['talk', 'out', 'graph'] as const) : (['talk', 'out'] as const)).map((value) => ({",
        "faces={labFaces(snapshot.task.id, hasGraph ? ['talk', 'out', 'graph'] : ['talk', 'out']).map((value) => ({",
      ],
      ['label: text.faces[value],', 'label: labFaceName(value) ?? text.faces[value],'],
      ['kbd: text.facesKbd[value],', "kbd: value === 'run' ? 'r' : text.facesKbd[value],"],
      [
        "else if (event.key === text.facesKbd.graph && hasGraph) setFace('graph')",
        "else if (event.key === text.facesKbd.graph && hasGraph) setFace('graph')\n      else if (event.key === 'r' && labHasFace(taskId)) setFace('run' as never)",
      ],
      [
        "{!embedded && shown === 'graph' && hasGraph ? (",
        "{!embedded && (shown as string) === 'run' ? (\n<LabFace snapshot={snapshot} />\n) : !embedded && shown === 'graph' && hasGraph ? (",
      ],
      // B: the lead's crew, over its composer.
      ['composer={composer}', 'composer={labComposer(snapshot, composer)}'],
    ],
  },
  {
    // What a task tells its lead, and its lead tells it, as a report line rather than "From the coordinator".
    file: join(here, '../../src/renderer/features/task/thread/TaskThread.tsx'),
    swaps: [
      [
        "import { HelperWork } from './HelperWork'",
        "import { HelperWork } from './HelperWork'\nimport { labReport } from '@lab-big-work/report'",
      ],
      [
        'return <Relayed key={block.id} title={block.title} body={block.body} data-item={block.id} />',
        'return labReport(block) ?? <Relayed key={block.id} title={block.title} body={block.body} data-item={block.id} />',
      ],
    ],
  },
]

const seam = (): Plugin => ({
  name: 'big-work-lab:seam',
  enforce: 'pre',
  transform(code, id) {
    const one = SEAMS.find((each) => each.file === id.split('?')[0])
    if (one === undefined) return null
    let out = code
    for (const [from, to] of one.swaps) {
      if (!out.includes(from)) throw new Error(`big work lab: "${from}" is no longer in ${one.file}; the seam needs updating`)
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
      '@lab-big-work/report': join(here, 'report.tsx'),
      '@lab-big-work': join(here, 'LabFace.tsx'),
      // The fixtures the tests share make their client with Vitest's spies; on a page, a spy is the function it wraps.
      vitest: join(here, 'vitest.ts'),
      '@althar/testing': join(here, 'testing.ts'),
    },
  },
  server: { port: 6247, strictPort: true },
})
