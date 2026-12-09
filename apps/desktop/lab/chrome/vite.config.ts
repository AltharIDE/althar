import { join } from 'node:path'

import react from '@vitejs/plugin-react'
import { defineConfig, type Plugin } from 'vite-plus'

/*
 * The chrome lab: the whole desktop app (its router, tabs and screens) on made-up data with no runtime, with a few
 * seams in the source as it is served, each putting one item's directions where the real thing is drawn
 * (lab/chrome/README.md). A seam names the words it replaces, and fails loudly where they've gone.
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
  // 1 · This Mac: the chip that leads the bar is marked, for each direction's look (looks.css).
  {
    file: join(renderer, 'features/homes/HomeConnections.tsx'),
    swaps: [['className={`${s.chip} ${s.leading}`}', 'className={`${s.chip} ${s.leading}`}\n          data-lab-chip=""']],
  },
  // 2 · Merges after checks: Ship under way and the waiting merge, as each direction says them.
  {
    file: join(renderer, 'features/task/Outputs.tsx'),
    prepend: "import { LabMerge } from '@lab/Merge'\n",
    swaps: [
      [
        'const sentBack = whenGreen?.back(first) ?? null',
        'const sentBack = whenGreen?.back(first) ?? null\n          const labLeave = waitsGreen && whenGreen !== undefined && first.queued !== true ? () => whenGreen.onLeave(first.url) : null',
      ],
      [
        '{...(actions.length === 0 ? {} : { actions })}\n              {...files}\n              {...(error === null && sentBack',
        '{...(actions.length === 0 ? {} : { actions: <LabMerge today={actions} leave={labLeave} change={first} /> })}\n              {...files}\n              {...(error === null && sentBack',
      ],
    ],
  },
  // 3 · Full screen: the bar keeps no room for lights the system doesn't draw.
  {
    file: join(renderer, 'features/tabs/TabsFrame.tsx'),
    swaps: [
      [
        "import { LoadMeter, Offline, ProjectTabs, TitleBar } from '@althar/ui/chrome'",
        "import { LoadMeter, Offline, ProjectTabs, TitleBar } from '@althar/ui/chrome'\nimport { useFullShift } from '@lab-state'",
      ],
      [
        'const chrome = useWindowChrome()\n  const online = useOnline()',
        'const chrome = useWindowChrome()\n  const labFull = useFullShift()\n  const online = useOnline()',
      ],
      ['lights={chrome.lights}', "lights={labFull ? 'none' : chrome.lights}"],
    ],
  },
  // 4 · The coordinator's bar: the project's screen draws the lab's bar, which draws today's where today's is picked.
  {
    file: join(renderer, 'features/project/ProjectView.tsx'),
    swaps: [
      [
        "import { MessageMotion } from '../../shared/thread/MessageMotion'",
        "import { MessageMotion } from '../../shared/thread/MessageMotion'\nimport { LabAsidesBar } from '@lab/Conversations'",
      ],
      ['<AsidesBar\n', '<LabAsidesBar Real={AsidesBar}\n'],
      ['<div ref={column} className={s.talk}', '<div ref={column} data-lab-talk="" className={s.talk}'],
    ],
  },
  // 4 · B: the project's header has a place for the conversations, before its name.
  {
    file: join(ui, 'chrome/ProjectHeader/ProjectHeader.tsx'),
    swaps: [
      [
        "import s from './ProjectHeader.module.css'",
        "import s from './ProjectHeader.module.css'\nimport { LabHeaderSlot } from '@lab/Conversations'",
      ],
      [
        '<Heading level={headingLevel} className={s.crumb} title={name}>',
        '<LabHeaderSlot />\n      <Heading level={headingLevel} className={s.crumb} title={name}>',
      ],
    ],
  },
  // 5 · The Run menu: its foot's words, and C's ⓘ in its field.
  {
    file: join(renderer, 'features/runs/Runs.tsx'),
    swaps: [
      ["  // What the list's foot says:", "  const labPicks = useRunNote(text.picks)\n  // What the list's foot says:"],
      [': text.picks)', ': labPicks)'],
    ],
    prepend: "import { useRunNote } from '@lab/RunNote'\n",
  },
  {
    file: join(ui, 'chrome/RunPlace/RunPlace.tsx'),
    swaps: [
      [
        '          onKeyDown={onKeyDown}\n        />\n      </div>',
        '          onKeyDown={onKeyDown}\n        />\n        <LabRunInfo />\n      </div>',
      ],
      [
        'note !== undefined && <p className={s.note}>{note}</p>',
        'note !== undefined && <p className={s.note} data-lab-run-note="">{note}</p>',
      ],
    ],
    prepend: "import { LabRunInfo } from '@lab/RunNote'\n",
  },
  // 6 · Artifacts: its rows found fuzzily, its header each direction's, its cards' titles marked where they matched.
  {
    file: join(ui, 'screens/Artifacts/Artifacts.tsx'),
    prepend:
      "import { LabArtifactsHead, LabMarked, labHides, labShownRows } from '@lab/Artifacts'\nimport { usePick as useLabPick } from '@lab-state'\n",
    swaps: [
      [
        '  const t = { ...artifactsText, ...text }\n  const [kind',
        "  const t = { ...artifactsText, ...text }\n  const labPick = useLabPick('artifacts')\n  const [kind",
      ],
      [
        'filtered(shownRows(canvases, chosen, words, sort, t.kinds), filter)',
        'filtered(labShownRows(labPick, shownRows as never, canvases, chosen as never, words, sort, t.kinds as never), filter)',
      ],
      ['[canvases, chosen, words, sort, t.kinds, filter],', '[canvases, chosen, words, sort, t.kinds, filter, labPick],'],
      [
        '        <header className={s.head}>',
        "        {labPick !== 'today' && !none && (\n          <LabArtifactsHead pick={labPick} t={t} present={present} chosen={chosen} setKind={setKind as never} words={words} setWords={setWords} filter={filter} narrow={narrow} sort={sort} setSort={setSort as never} layout={layout} lay={lay} canvases={canvases} shown={rows.length} onOpen={openRow} rows={rows} />\n        )}\n        <header className={s.head} style={none ? undefined : labHides(labPick)}>",
      ],
      ['            <div className={s.tools}>', '            <div className={s.tools} style={labHides(labPick)}>'],
      ['<span className={s.cardTitle}>{row.title}</span>', '<span className={s.cardTitle}><LabMarked text={row.title} /></span>'],
    ],
  },
  // 7 · Automations: the cards, each direction's.
  {
    file: join(ui, 'screens/Automations/Automations.tsx'),
    prepend: "import { LabAutomationCards } from '@lab/Automations'\n",
    swaps: [
      [
        '            <div className={cx(s.cards, allPaused && s.cardsPaused)}>\n              {automations.map((one) => (\n                <Tile key={one.id} one={one} onOpen={onOpen} t={t} />\n              ))}\n            </div>',
        '            <LabAutomationCards automations={automations} onOpen={onOpen} onNew={onNew} starters={starters} t={t} Tile={Tile} className={cx(s.cards, allPaused && s.cardsPaused)} />',
      ],
    ],
  },
  // 8 · Settings: the kit's SettingGroup and SettingRow (and SettingSwitch, made of it) drawn as the system's parts.
  {
    file: join(ui, 'setup/Preferences/Preferences.tsx'),
    prepend: "import { LabSettingGroup, LabSettingRow } from '@lab/settings/system'\n",
    swaps: [
      [
        'export function SettingGroup(',
        'export function SettingGroup(props: SettingGroupProps) {\n  return <LabSettingGroup props={props} Today={SettingGroupToday as never} />\n}\nfunction SettingGroupToday(',
      ],
      [
        'export function SettingRow(',
        'export function SettingRow(props: SettingRowProps) {\n  return <LabSettingRow props={props} Today={SettingRowToday as never} />\n}\nfunction SettingRowToday(',
      ],
    ],
  },
  // 8 · The project's settings: no quick cards, a lede under each page's title, the system's pages where they're drawn.
  {
    file: join(renderer, 'features/projectSettings/ProjectSettingsPage.tsx'),
    prepend: "import { LabSectionBody, labHead } from '@lab/settings/LabSectionBody'\nimport { usePick as useLabPick } from '@lab-state'\n",
    swaps: [
      [
        '  const open = projectSectionText[section]\n',
        "  const open = projectSectionText[section]\n  const labPick = useLabPick('settings')\n",
      ],
      ['        title={open.title}\n', "        {...labHead(labPick, section, open.title, model.name ?? '')}\n"],
      [
        "            <ProjectQuickCards model={model} onOpen={() => onSection('tasks')} />",
        "            {labPick === 'today' && <ProjectQuickCards model={model} onOpen={() => onSection('tasks')} />}",
      ],
      ['        <SectionBody\n', '        <LabSectionBody pick={labPick} Today={SectionBody as never}\n'],
    ],
  },
  // 8 · Rules: today's sentences, its sandbox and tally in the system's parts under them.
  {
    file: join(renderer, 'features/rules/RulesSection.tsx'),
    prepend: "import { LabProjectRules } from '@lab/settings/LabSectionBody'\n",
    swaps: [
      [
        '          <ProjectRules\n            project={project}',
        '          <LabProjectRules Real={ProjectRules as never}\n            project={project}',
      ],
    ],
  },
  // 8 · Althar's own settings: a lede under each page's title.
  {
    file: join(renderer, 'features/settings/SettingsPage.tsx'),
    prepend: "import { useAltharLede } from '@lab/settings/LabSectionBody'\n",
    swaps: [
      [
        '    <SettingsLayout\n      section={section}\n      title={open.title}\n',
        '    <SettingsLayout\n      section={section}\n      title={open.title}\n      {...labLede}\n',
      ],
      ['  return (\n    <SettingsLayout', '  const labLede = useAltharLede(section)\n  return (\n    <SettingsLayout'],
    ],
  },
]

const seam = (): Plugin => ({
  name: 'chrome-lab:seam',
  enforce: 'pre',
  transform(code, id) {
    const one = SEAMS.find((each) => each.file === id.split('?')[0])
    if (one === undefined) return null
    let out = (one.prepend ?? '') + code
    for (const [from, to] of one.swaps) {
      if (!out.includes(from)) throw new Error(`chrome lab: "${from}" is no longer in ${one.file}; the seam needs updating`)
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
      '@lab': join(here, 'directions'),
      // The fixtures the tests share make their client with Vitest's spies; on a page, a spy is the function it wraps.
      vitest: join(here, 'vitest.ts'),
      '@althar/testing': join(here, 'testing.ts'),
    },
  },
  server: { port: 6196, strictPort: true },
})

export { renderer, ui }
