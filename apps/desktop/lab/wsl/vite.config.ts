import { join } from 'node:path'

import react from '@vitejs/plugin-react'
import { defineConfig, type Plugin } from 'vite-plus'

/*
 * The WSL lab: the whole desktop app (its router, tabs and screens) on made-up data with no runtime, as it is on a PC
 * with Windows, with a few seams in the source as it is served, each putting a direction where the real thing is drawn
 * (lab/wsl/README.md). A seam names the words it replaces, and fails loudly where they've gone. Nothing outside lab/wsl
 * changes.
 */

const here = import.meta.dirname
const renderer = join(here, '../../src/renderer')

const homes = join(renderer, 'features/homes')

const SEAMS: ReadonlyArray<{
  readonly file: string
  readonly swaps: ReadonlyArray<readonly [string, string]>
  /** Imports the seam's words need, put first. */
  readonly prepend?: string
}> = [
  // A: Connect a home's ways, with WSL on this PC first where it has a distro; its detail under them.
  {
    file: join(homes, 'Drawing.tsx'),
    prepend: "import { LabWslDetail, LabWslRoute, labRoutesStyle, labSshEasiest, labWslName } from '@lab/LabWslRoute'\n",
    swaps: [
      [
        '      <div className={s.routes} role="radiogroup" aria-label={text.howToSetUp}>\n',
        '      <div className={s.routes} style={labRoutesStyle()} role="radiogroup" aria-label={text.howToSetUp}>\n        <LabWslRoute route={route} onRoute={onRoute} Card={RouteCard} />\n',
      ],
      ['{...(installs ? { tag: text.easiest } : {})}', '{...(installs && labSshEasiest() ? { tag: text.easiest } : {})}'],
      // Over WSL, the drawing's other card is the distro, not a server.
      [
        "  const name = view === 'form' ? flow.name.trim() : text.yourServer",
        "  const name = view === 'form' ? flow.name.trim() : how === 'wsl' ? labWslName() : text.yourServer",
      ],
      ["      there={{\n        icon: 'home',", "      there={{\n        icon: how === 'wsl' ? 'terminal' : 'home',"],
      [
        "      {route === 'ssh' && installs ? (",
        "      {route === 'wsl' ? (\n        <LabWslDetail className={s.detail} copy={s.copy} />\n      ) : route === 'ssh' && installs ? (",
      ],
    ],
  },
  // A: the dialog starts on WSL, says how over its line, and Continue on WSL opens its walk.
  {
    file: join(homes, 'ConnectHome.tsx'),
    prepend: "import { labContinue, labRoute } from '@lab/LabWslRoute'\n",
    swaps: [
      ["useState<Route>('ssh')", 'useState<Route>(labRoute() as Route)'],
      [
        "    if (view === 'setup')\n      return morph(",
        "    if (view === 'setup' && labContinue(route, onClose)) return\n    if (view === 'setup')\n      return morph(",
      ],
      ["route === 'ssh' ? text.continue : text.pasteCode", "route !== 'pair' ? text.continue : text.pasteCode"],
      [
        "const how = view === 'intro' ? text.alwaysOn : (",
        "const how = view === 'intro' ? text.alwaysOn : view === 'setup' && route === 'wsl' ? 'wsl' : (",
      ],
    ],
  },
  // B: the homes' menu lists WSL's distros; a WSL home says where it is and has a terminal for its glyph (A–C); the
  // chip's row says a setup under way (B, C).
  {
    file: join(homes, 'HomeConnections.tsx'),
    prepend:
      "import { LabWslChip, LabWslMenuGroup } from '@lab/LabWslMenuGroup'\nimport { labGlyph, labWhere, labWhereNode } from '@lab/where'\n",
    swaps: [
      ['        {others.map(item)}\n      </MenuGroup>\n', '        {others.map(item)}\n      </MenuGroup>\n      <LabWslMenuGroup />\n'],
      [
        "lead={<Icon name={home.local ? 'computer' : 'home'} />}",
        "lead={<Icon name={home.local ? 'computer' : (labGlyph(saved.find((one) => one.id === home.id), 'home') as never)} />}",
      ],
      ["<span className={s.target}>{target.ssh?.target ?? target.https?.origin ?? ''}</span>", 'labWhereNode(target, s.target)'],
      [
        "lead={<Icon name={remote === null ? 'computer' : 'home'} />}",
        "lead={<Icon name={remote === null ? 'computer' : (labGlyph(remote, 'home') as never)} />}",
      ],
      ["<span className={s.target}>{remote.ssh?.target ?? remote.https?.origin ?? ''}</span>", 'labWhereNode(remote, s.target)'],
      [
        "remote === null ? undefined : (remote.ssh?.target ?? remote.https?.origin ?? '')",
        'remote === null ? undefined : labWhere(remote)',
      ],
      [
        "<Icon name={down ? 'unlinked' : remote === null ? 'computer' : 'home'} size={15} />",
        "<Icon name={down ? 'unlinked' : remote === null ? 'computer' : (labGlyph(remote, 'home') as never)} size={15} />",
      ],
      ['        {setting}\n        {menu(', '        <LabWslChip />\n        {setting}\n        {menu('],
      ['      {setting}\n    </span>\n  )\n}', '      {setting}\n      <LabWslChip />\n    </span>\n  )\n}'],
    ],
  },
  // Manage homes: a WSL home says where it is in words, with a terminal for its glyph.
  {
    file: join(homes, 'ManageHomes.tsx'),
    prepend: "import { labGlyph, labWhere, labWhereFace } from '@lab/where'\n",
    swaps: [
      [
        "<Icon name={live === 'down' ? 'unlinked' : 'home'} size={15} />",
        "<Icon name={live === 'down' ? 'unlinked' : (labGlyph(home, 'home') as never)} size={15} />",
      ],
      ["title={home.ssh?.target ?? home.https?.origin ?? ''}", 'style={labWhereFace(home)} title={labWhere(home)}'],
      [
        "{copied ? text.identityCopied : (home.ssh?.target ?? home.https?.origin ?? '')}",
        '{copied ? text.identityCopied : labWhere(home)}',
      ],
    ],
  },
  // D: a project that runs in WSL on This PC's own home says so on its row.
  {
    file: join(here, '../../../../packages/ui/src/home/ProjectList/ProjectList.tsx'),
    prepend: "import { labRowNote } from '@lab/LabWslFolder'\n",
    swaps: [['{said && <span className={s.said}>{said}</span>}', '{said && <span className={s.said}>{labRowNote(p.id, said)}</span>}']],
  },
  // C, D: a folder in WSL, picked on New project, says where it is in the folder way's room.
  {
    file: join(renderer, 'features/newProject/SetupSide.tsx'),
    prepend: "import { LabWslFolder } from '@lab/LabWslFolder'\n",
    swaps: [
      [
        'return <SetupDrop onChoose={onChoose} over={dropping} />',
        'return (\n        <LabWslFolder onChoose={onChoose}>\n          <SetupDrop onChoose={onChoose} over={dropping} />\n        </LabWslFolder>\n      )',
      ],
    ],
  },
]

const seam = (): Plugin => ({
  name: 'wsl-lab:seam',
  enforce: 'pre',
  transform(code, id) {
    const one = SEAMS.find((each) => each.file === id.split('?')[0])
    if (one === undefined) return null
    let out = (one.prepend ?? '') + code
    for (const [from, to] of one.swaps) {
      if (!out.includes(from)) throw new Error(`wsl lab: "${from}" is no longer in ${one.file}; the seam needs updating`)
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
  server: { port: 6198, strictPort: true },
  // A build, for a copy to share: by relative paths, so it's served from any folder (`vp build --config lab/wsl/vite.config.ts`).
  base: './',
  build: { outDir: join(here, 'dist'), emptyOutDir: true },
})
