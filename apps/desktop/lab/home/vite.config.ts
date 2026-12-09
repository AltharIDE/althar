import { join } from 'node:path'

import react from '@vitejs/plugin-react'
import { defineConfig, type Plugin } from 'vite-plus'

/*
 * The home lab: the whole desktop app (its router, tabs and screens) on made-up data with no runtime, with a few seams
 * in the source as it is served, each putting the home's directions where the real thing is drawn (lab/home/README.md).
 * A seam names the words it replaces, and fails loudly where they've gone. Nothing outside lab/home changes.
 */

const here = import.meta.dirname
const renderer = join(here, '../../src/renderer')

const SEAMS: ReadonlyArray<{
  readonly file: string
  readonly swaps: ReadonlyArray<readonly [string, string]>
  /** Imports the seam's words need, put first. */
  readonly prepend?: string
}> = [
  // The home: the kit's Home, given everything the real home worked out, drawn as the direction picked draws it.
  {
    file: join(renderer, 'features/home/HomeView.tsx'),
    prepend: "import { LabHome } from '@lab/LabHome'\n",
    swaps: [['          <Home\n', '          <LabHome Real={Home} onTask={onTask}\n']],
  },
  // A–C · a chat on This Mac has no coordinator: its agent signs its turns as itself, as a task's lead does.
  {
    file: join(renderer, 'features/task/TaskView.tsx'),
    swaps: [
      [
        '{...(embedded && artifact === undefined ? { signed: coordinatorSigned } : {})}',
        "{...(embedded && artifact === undefined && model.snapshot?.project.id !== 'p_this_mac' ? { signed: coordinatorSigned } : {})}",
      ],
    ],
  },
  // C · the window's bar: Ask beside the home, on every screen.
  {
    file: join(renderer, 'features/tabs/TabsFrame.tsx'),
    prepend: "import { LabBarAsk } from '@lab/c/Drop'\n",
    swaps: [['      start={<HomeButton place="start" />}', '      start={<><HomeButton place="start" /><LabBarAsk /></>}']],
  },
]

const seam = (): Plugin => ({
  name: 'home-lab:seam',
  enforce: 'pre',
  transform(code, id) {
    const one = SEAMS.find((each) => each.file === id.split('?')[0])
    if (one === undefined) return null
    let out = (one.prepend ?? '') + code
    for (const [from, to] of one.swaps) {
      if (!out.includes(from)) throw new Error(`home lab: "${from}" is no longer in ${one.file}; the seam needs updating`)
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
      '@lab': join(here, 'directions'),
      // The fixtures the tests share make their client with Vitest's spies; on a page, a spy is the function it wraps.
      vitest: join(here, 'vitest.ts'),
      '@althar/testing': join(here, 'testing.ts'),
    },
  },
  server: { port: 6197, strictPort: true },
})
