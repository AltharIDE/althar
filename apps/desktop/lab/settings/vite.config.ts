import { join } from 'node:path'

import react from '@vitejs/plugin-react'
import { defineConfig, type Plugin } from 'vite-plus'

/*
 * The settings lab: the whole desktop app (its router, tabs and screens) on made-up data with no runtime, with a few
 * seams in the source as it is served (README.md). Each seam hands a kit part, or a page, to the settings system while
 * a look other than today's is picked; today's draws as it is. A seam names the words it replaces, and fails loudly
 * where they've gone.
 */

const here = import.meta.dirname
const ui = join(here, '../../../../packages/ui/src')
const renderer = join(here, '../../src/renderer')

const SEAMS: ReadonlyArray<{
  readonly file: string
  readonly swaps: ReadonlyArray<readonly [string, string]>
  /** Imports the seam's words need, put first. */
  readonly prepend?: string
}> = [
  // The page every settings section is on: the system's Page.
  {
    file: join(ui, 'setup/SettingsLayout/SettingsLayout.tsx'),
    prepend: "import { LabSettingsLayout } from '@lab/system/LabSettingsLayout'\n",
    swaps: [
      [
        'export function SettingsLayout(',
        'export function SettingsLayout(props: SettingsLayoutProps) {\n  return <LabSettingsLayout props={props} Today={SettingsLayoutToday} />\n}\nfunction SettingsLayoutToday(',
      ],
    ],
  },
  // The kit's generic parts, which most of Althar's own pages are made of: the system's Section, Rows and Row.
  {
    file: join(ui, 'setup/Preferences/Preferences.tsx'),
    prepend: "import { LabSettingGroup, LabSettingList, LabSettingRow } from '@lab/system/LabSettingsLayout'\n",
    swaps: [
      [
        'export function SettingList(',
        'export function SettingList(props: SettingListProps) {\n  return <LabSettingList props={props} Today={SettingListToday} />\n}\nfunction SettingListToday(',
      ],
      [
        'export function SettingGroup(',
        'export function SettingGroup(props: SettingGroupProps) {\n  return <LabSettingGroup props={props} Today={SettingGroupToday} />\n}\nfunction SettingGroupToday(',
      ],
      [
        'export function SettingRow(',
        'export function SettingRow(props: SettingRowProps) {\n  return <LabSettingRow props={props} Today={SettingRowToday} />\n}\nfunction SettingRowToday(',
      ],
    ],
  },
  // A project's settings: no quick cards on its side, and the system's own pages where they're drawn.
  {
    file: join(renderer, 'features/projectSettings/ProjectSettingsPage.tsx'),
    prepend: "import { LabProjectBody } from '@lab/pages/project/ProjectBody'\nimport { useLook as useLabLook } from '@lab-state'\n",
    swaps: [
      ['  const open = projectSectionText[section]\n', '  const open = projectSectionText[section]\n  const labLook = useLabLook()\n'],
      [
        "            <ProjectQuickCards model={model} onOpen={() => onSection('tasks')} />",
        "            {labLook === 'today' && <ProjectQuickCards model={model} onOpen={() => onSection('tasks')} />}",
      ],
      ['        <SectionBody\n', '        <LabProjectBody look={labLook} Today={SectionBody as never} onConnectLab={setConnecting}\n'],
    ],
  },
]

const seam = (): Plugin => ({
  name: 'settings-lab:seam',
  enforce: 'pre',
  transform(code, id) {
    const one = SEAMS.find((each) => each.file === id.split('?')[0])
    if (one === undefined) return null
    let out = (one.prepend ?? '') + code
    for (const [from, to] of one.swaps) {
      if (!out.includes(from)) throw new Error(`settings lab: "${from}" is no longer in ${one.file}; the seam needs updating`)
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
      '@lab-state': join(here, 'state.ts'),
      '@lab': here,
      // The fixtures the tests share make their client with Vitest's spies; on a page, a spy is the function it wraps.
      vitest: join(here, 'vitest.ts'),
      '@althar/testing': join(here, 'testing.ts'),
    },
  },
  server: { port: 6236, strictPort: true },
})

export { renderer, ui }
