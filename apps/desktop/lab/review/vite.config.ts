import { join } from 'node:path'

import react from '@vitejs/plugin-react'
import { defineConfig, type Plugin } from 'vite-plus'

/*
 * The review lab: the whole desktop app (its router, tabs and screens) on
 * made-up data with no runtime, opened on a task with a big change and its
 * change view open. Two seams in the source as it is served put the lab's
 * directions where the task's change view opens (lab/review/README.md).
 */

const here = import.meta.dirname
const task = join(here, '../../src/renderer/features/task')

/** A file's text, changed where it says: each seam names the words it replaces, and fails loudly where they've gone. */
const SEAMS: ReadonlyArray<{ readonly file: string; readonly swaps: ReadonlyArray<readonly [string, string]> }> = [
  {
    // The change view is the lab's: today's, or a direction's guided review, as the bar says.
    file: join(task, 'TaskView.tsx'),
    swaps: [
      [
        "import { ChangeView, type FileView } from '@althar/ui/outputs'",
        "import { type FileView } from '@althar/ui/outputs'\nimport { LabReview as ChangeView } from '@lab-review'",
      ],
    ],
  },
  {
    // The task opens with its change open, the first time.
    file: join(task, 'outputs/useChanges.ts'),
    swaps: [['const [open, setOpen] = useState(false)', 'const [open, setOpen] = useState(globalThis.__labReviewOpen === true)']],
  },
]

const seam = (): Plugin => ({
  name: 'review-lab:seam',
  enforce: 'pre',
  transform(code, id) {
    const one = SEAMS.find((each) => each.file === id.split('?')[0])
    if (one === undefined) return null
    let out = code
    for (const [from, to] of one.swaps) {
      if (!out.includes(from)) throw new Error(`review lab: "${from}" is no longer in ${one.file}; the seam needs updating`)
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
      '@lab-review': join(here, 'LabReview.tsx'),
      // The dialog the kit's change view is drawn in, for the directions' own.
      'radix-ui': join(here, '../../../../packages/ui/node_modules/radix-ui'),
      // The fixtures the tests share make their client with Vitest's spies; on a page, a spy is the function it wraps.
      vitest: join(here, 'vitest.ts'),
      '@althar/testing': join(here, 'testing.ts'),
    },
  },
  server: { port: 6231, strictPort: true },
})
