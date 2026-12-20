import { join } from 'node:path'

import react from '@vitejs/plugin-react'
import { defineConfig, type Plugin } from 'vite-plus'

/*
 * The threads lab: the whole desktop app (its router, tabs and screens) on
 * made-up data with no runtime, with a view beside Tasks in a project's
 * header for its ongoing threads. A few seams in the source as it is served
 * (the kit's Room, its view switch and its words, and the project's screen)
 * put it there; each direction draws the view (lab/threads/README.md).
 */

const here = import.meta.dirname
const ui = join(here, '../../../../packages/ui/src')
const words = join(here, '../../../../packages/words/src')
const project = join(here, '../../src/renderer/features/project/ProjectView.tsx')

/** A file's text, changed where it says: each seam names the words it replaces, and fails loudly where they've gone. */
const SEAMS: ReadonlyArray<{ readonly file: string; readonly swaps: ReadonlyArray<readonly [string, string]> }> = [
  {
    file: join(ui, 'foundations/vocabulary.ts'),
    swaps: [["Artifacts = 'artifacts',", "Artifacts = 'artifacts',\n  Threads = 'threads',"]],
  },
  {
    file: join(ui, 'chrome/RoomSwitch/RoomSwitch.tsx'),
    swaps: [
      [
        '[Room.Both, Room.Artifacts, Room.Automations, Room.Settings] as const',
        '[Room.Both, Room.Threads, Room.Artifacts, Room.Automations, Room.Settings] as const',
      ],
    ],
  },
  {
    // The view's name is the direction's: read each time the header draws.
    file: join(words, 'en/kit/chrome/project.ts'),
    swaps: [["artifacts: 'Artifacts',", "artifacts: 'Artifacts',\n    get threads() { return globalThis.__labTab ?? 'Threads' },"]],
  },
  {
    file: project,
    swaps: [
      [
        "import { MessageMotion } from '../../shared/thread/MessageMotion'",
        "import { MessageMotion } from '../../shared/thread/MessageMotion'\nimport { LabThreads, LabThreadsPane, useLabHome } from '@lab-threads'",
      ],
      // Direction C keeps the project's home on the view: the coordinator's conversation, and its threads where the board is.
      [
        'const panes = shownOf(room)',
        'const labHome = useLabHome(room)\n  const panes = labHome ? { talk: true, board: true } : shownOf(room)',
      ],
      [
        ') : room === Room.Artifacts ? (',
        ') : room === Room.Threads && !labHome ? (\n<LabThreads projectId={projectId} onTask={onTask} />\n) : room === Room.Artifacts ? (',
      ],
      [
        '{panes.board && (',
        '{labHome && <div className={s.board}><LabThreadsPane projectId={projectId} onTask={onTask} /></div>}\n{panes.board && !labHome && (',
      ],
    ],
  },
]

const seam = (): Plugin => ({
  name: 'threads-lab:seam',
  enforce: 'pre',
  transform(code, id) {
    const one = SEAMS.find((each) => each.file === id.split('?')[0])
    if (one === undefined) return null
    let out = code
    for (const [from, to] of one.swaps) {
      if (!out.includes(from)) throw new Error(`threads lab: "${from}" is no longer in ${one.file}; the seam needs updating`)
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
      '@lab-threads': join(here, 'LabThreads.tsx'),
      // The fixtures the tests share make their client with Vitest's spies; on a page, a spy is the function it wraps.
      vitest: join(here, 'vitest.ts'),
      '@althar/testing': join(here, 'testing.ts'),
    },
  },
  server: { port: 6214, strictPort: true },
})
