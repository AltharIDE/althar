import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'

import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test'

import { command, move, report, retitled } from '../../../scripts/structure/mover'
import {
  balanced,
  clean,
  expandBraces,
  extensionOf,
  globFolder,
  globTest,
  joinBraces,
  type Moves,
  resolve,
  specifier,
  treeOf,
} from '../../../scripts/structure/paths'
import { rewrite } from '../../../scripts/structure/references'
import { realPath, removeTreeSync } from '../src/setup/files'

/*
 * The reorganization's mover (scripts/structure/move.ts; docs/decisions/foundations.md, "How the code is laid out"),
 * on a small repository shaped like this one: what it moves, each kind of reference it rewrites, what it lists rather
 * than guesses, and that a second run changes nothing. It is a script of the repository's root, read here by its path.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Mover', '-c', 'user.email=mover@althar.test', ...args], { cwd, encoding: 'utf8' }).trim()

const folders: Array<string> = []
afterEach(() => {
  for (const folder of folders.splice(0)) removeTreeSync(folder)
})

/** A repository of these files, committed. */
const repository = (files: Readonly<Record<string, string>>) => {
  const root = realPath(mkdtempSync(join(tmpdir(), 'althar-mover-')))
  folders.push(root)
  for (const [path, text] of Object.entries(files)) {
    mkdirSync(dirname(join(root, path)), { recursive: true })
    writeFileSync(join(root, path), text)
  }
  git(root, 'init', '-q', '-b', 'main')
  git(root, 'add', '-A')
  git(root, 'commit', '-q', '-m', 'Start')
  return root
}

const json = (value: unknown) => `${JSON.stringify(value, null, 2)}\n`

const FILES: Record<string, string> = {
  'package.json': json({ name: 'shaped', workspaces: ['packages/*'] }),
  'packages/core/package.json': json({
    name: '@shaped/core',
    main: './src/Main.ts',
    exports: { '.': './src/index.ts', './sessions': './src/Sessions.ts' },
    bin: { core: './src/cli/run.ts' },
    files: ['src/cli'],
    scripts: { check: 'bun scripts/check.ts src/Sessions.ts' },
  }),
  'packages/core/tsconfig.json': json({ compilerOptions: { paths: { '#sessions': ['./src/Sessions.ts'] } }, include: ['src', 'tests'] }),
  'packages/core/layers.js': [
    'export const layers = {',
    "  root: 'packages/core/src',",
    "  file: 'packages/core/layers.js',",
    "  layers: [{ name: 'all', modules: ['index.ts', 'Main.ts', 'Sessions.ts', 'turns.ts', 'cli/**', 'ui/**', 'base.css'] }],",
    '  exceptions: [],',
    '}',
    '',
  ].join('\n'),
  'packages/core/vite.config.ts':
    "export default { build: { lib: { entry: 'src/Main.ts' } }, test: { include: ['tests/**/*.test.ts'] } }\n",
  'packages/core/src/index.ts': "export { Sessions } from './Sessions'\nexport * from './cli'\n",
  'packages/core/src/Main.ts': [
    "import { Sessions } from './Sessions.js'",
    "import type { Turn } from './turns.ts'",
    "export const main = async (): Promise<Turn> => (await import('./Sessions')).Sessions",
    '',
  ].join('\n'),
  'packages/core/src/Sessions.ts': [
    '// Turns come from turns.ts (see ./turns.ts), and the commands from cli/run.ts.',
    "import { join } from 'node:path'",
    "import { turn } from './turns'",
    'export const Sessions = turn',
    "export const here = new URL('./turns.ts', import.meta.url)",
    "export const tests = join(import.meta.dirname, '..', 'tests')",
    '',
  ].join('\n'),
  'packages/core/src/turns.ts': 'export const turn = 1\nexport type Turn = number\n',
  'packages/core/src/cli/index.ts': 'export const cli = 1\n',
  'packages/core/src/cli/run.ts': [
    "import { Sessions } from '../Sessions'",
    "const pages = import.meta.glob('../ui/*.tsx')",
    "const turns = require('../turns')",
    'export const run = [Sessions, pages, turns]',
    '',
  ].join('\n'),
  'packages/core/src/ui/Card.tsx': "import styles from './Card.module.css'\nexport const Card = () => styles\n",
  'packages/core/src/ui/Card.module.css': ".card {\n  composes: base from '../base.css';\n}\n",
  'packages/core/src/base.css': '.base {\n  color: red;\n}\n',
  'packages/core/tests/sessions.test.ts': [
    "import { vi } from 'vitest'",
    "import { Sessions } from '../src/Sessions'",
    "vi.mock('../src/turns', async () => vi.importActual('../src/turns'))",
    "export const sample = ['packages/core/src/Sessions.ts', Sessions]",
    // A sample of the package's code, which names its modules from src/; and a word that is a module's name too.
    "export const code = [`import { Sessions } from './Sessions'`, 'turns']",
    '',
  ].join('\n'),
  'packages/core/README.md': 'See [Sessions](src/Sessions.ts) and `src/turns.ts`, the `Sessions.ts` file; `index.ts` is the entry.\n',
  'packages/other/package.json': json({ name: '@shaped/other' }),
  'packages/other/src/index.ts': 'export const other = 1\n',
  'packages/other/src/Main.ts': 'export const main = 1\n',
  'docs/guide.md':
    'Read [the sessions](../packages/core/src/Sessions.ts#L3), `packages/core/src/turns.ts`, `Sessions.ts` and `Main.ts`, or https://example.com/packages/core/src/Sessions.ts.\n',
  '.github/workflows/core.yml': [
    'on:',
    '  pull_request:',
    "    paths: ['packages/core/src/{Sessions,turns}.ts', 'packages/core/src/cli/**']",
    '# Runs packages/core/src/Main.ts.',
    '',
  ].join('\n'),
  '.github/measures.json': json({ counted: { calls: { what: 'Calls in packages/core/src/Sessions.ts, by name.', baseline: 1 } } }),
  '.github/scripts/count.py': "SESSIONS = 'packages/core/src/Sessions.ts'\n",
  '.github/scripts/test_count.py': "TREE = {'packages/core/src/Sessions.ts': ''}\n",
  'packages/testing/durations.json': json({ platforms: { linux: { 'packages/core/tests/sessions.test.ts': 100 } } }),
  'apps/desktop/release-notes/0.1.0.md': 'Open `Sessions.ts:3` from a thread.\n',
  'scripts/structure/moves/core.json': json({
    moves: {
      'packages/core/src/Sessions.ts': 'packages/core/src/sessions/sessions.ts',
      'packages/core/src/turns.ts': 'packages/core/src/sessions/turns.ts',
      'packages/core/src/Main.ts': 'packages/core/src/main.ts',
      'packages/core/src/cli/': 'packages/core/src/commands/',
      'packages/core/src/base.css': 'packages/core/src/styles/base.css',
      'packages/core/tests/sessions.test.ts': 'packages/core/tests/sessions/sessions.test.ts',
      'packages/core/src/gone.ts': 'packages/core/src/somewhere/gone.ts',
    },
  }),
}

const read = (root: string, path: string) => readFileSync(join(root, path), 'utf8')

describe('the mover', () => {
  it('moves the files and folders a mapping names, with git, and skips one that is gone', () => {
    const root = repository(FILES)
    const summary = move({ root })
    expect(summary.refused).toEqual([])
    expect(summary.moved).toHaveLength(7)
    expect(summary.caseOnly).toBe(1)
    expect(summary.gone).toEqual(['packages/core/src/gone.ts'])
    const status = git(root, 'status', '--porcelain')
    expect(status).toMatch(/^R. packages\/core\/src\/Main\.ts -> packages\/core\/src\/main\.ts$/m)
    expect(status).toContain('packages/core/src/cli/run.ts -> packages/core/src/commands/run.ts')
    expect(git(root, 'ls-files', 'packages/core/src')).not.toMatch(/Main\.ts|Sessions\.ts|\/cli\//)
    expect(existsSync(join(root, 'packages/core/src/cli'))).toBe(false)
    expect(report(summary)).toContain('Moved 7 files, 1 of them only in case.')
  })

  it('rewrites relative imports, exports, import(), require, mocks and globs, as each was written', () => {
    const root = repository(FILES)
    move({ root })
    expect(read(root, 'packages/core/src/index.ts')).toBe("export { Sessions } from './sessions/sessions'\nexport * from './commands'\n")
    expect(read(root, 'packages/core/src/main.ts')).toBe(
      [
        "import { Sessions } from './sessions/sessions.js'",
        "import type { Turn } from './sessions/turns.ts'",
        "export const main = async (): Promise<Turn> => (await import('./sessions/sessions')).Sessions",
        '',
      ].join('\n'),
    )
    expect(read(root, 'packages/core/src/commands/run.ts')).toBe(
      [
        "import { Sessions } from '../sessions/sessions'",
        "const pages = import.meta.glob('../ui/*.tsx')",
        "const turns = require('../sessions/turns')",
        'export const run = [Sessions, pages, turns]',
        '',
      ].join('\n'),
    )
    const test = read(root, 'packages/core/tests/sessions/sessions.test.ts')
    expect(test).toContain("import { Sessions } from '../../src/sessions/sessions'")
    expect(test).toContain("vi.mock('../../src/sessions/turns', async () => vi.importActual('../../src/sessions/turns'))")
    expect(read(root, 'packages/core/src/ui/Card.module.css')).toContain("composes: base from '../styles/base.css';")
  })

  it('rewrites a path from the file itself, in a moved file too', () => {
    const root = repository(FILES)
    move({ root })
    const sessions = read(root, 'packages/core/src/sessions/sessions.ts')
    expect(sessions).toContain("import { turn } from './turns'")
    expect(sessions).toContain("new URL('./turns.ts', import.meta.url)")
    expect(sessions).toContain("join(import.meta.dirname, '../../tests')")
    expect(sessions).toContain('// Turns come from turns.ts (see ./turns.ts), and the commands from commands/run.ts.')
  })

  it("rewrites package.json's exports, main, bin, files and scripts, a tsconfig's paths, configs and a layers table", () => {
    const root = repository(FILES)
    move({ root })
    expect(JSON.parse(read(root, 'packages/core/package.json'))).toMatchObject({
      main: './src/main.ts',
      exports: { '.': './src/index.ts', './sessions': './src/sessions/sessions.ts' },
      bin: { core: './src/commands/run.ts' },
      files: ['src/commands'],
      scripts: { check: 'bun scripts/check.ts src/sessions/sessions.ts' },
    })
    expect(JSON.parse(read(root, 'packages/core/tsconfig.json'))).toMatchObject({
      compilerOptions: { paths: { '#sessions': ['./src/sessions/sessions.ts'] } },
      include: ['src', 'tests'],
    })
    expect(read(root, 'packages/core/vite.config.ts')).toContain("entry: 'src/main.ts'")
    expect(read(root, 'packages/core/layers.js')).toContain(
      "modules: ['index.ts', 'main.ts', 'sessions/sessions.ts', 'sessions/turns.ts', 'commands/**', 'ui/**', 'styles/base.css']",
    )
  })

  it("rewrites .github's paths: workflow filters and their braces, measures, scripts and the tests' durations", () => {
    const root = repository(FILES)
    move({ root })
    const workflow = read(root, '.github/workflows/core.yml')
    expect(workflow).toContain("paths: ['packages/core/src/sessions/{sessions,turns}.ts', 'packages/core/src/commands/**']")
    expect(workflow).toContain('# Runs packages/core/src/main.ts.')
    expect(JSON.parse(read(root, '.github/measures.json')).counted.calls.what).toBe(
      'Calls in packages/core/src/sessions/sessions.ts, by name.',
    )
    expect(read(root, '.github/scripts/count.py')).toBe("SESSIONS = 'packages/core/src/sessions/sessions.ts'\n")
    expect(Object.keys(JSON.parse(read(root, 'packages/testing/durations.json')).platforms.linux)).toEqual([
      'packages/core/tests/sessions/sessions.test.ts',
    ])
  })

  it('rewrites links and mentions in docs, a bare name only where it is one file, and lists the rest', () => {
    const root = repository(FILES)
    const summary = move({ root })
    expect(read(root, 'packages/core/README.md')).toBe(
      'See [Sessions](src/sessions/sessions.ts) and `src/sessions/turns.ts`, the `sessions/sessions.ts` file; `index.ts` is the entry.\n',
    )
    expect(read(root, 'docs/guide.md')).toBe(
      'Read [the sessions](../packages/core/src/sessions/sessions.ts#L3), `packages/core/src/sessions/turns.ts`, `sessions.ts` and `Main.ts`, or https://example.com/packages/core/src/Sessions.ts.\n',
    )
    expect(summary.ambiguous).toEqual([
      { name: 'Main.ts', at: 'docs/guide.md:1', could: ['packages/core/src/Main.ts', 'packages/other/src/Main.ts'] },
    ])
    // A release's notes are history, and the mappings say where files were.
    expect(read(root, 'apps/desktop/release-notes/0.1.0.md')).toBe(FILES['apps/desktop/release-notes/0.1.0.md'])
    expect(read(root, 'scripts/structure/moves/core.json')).toBe(FILES['scripts/structure/moves/core.json'])
  })

  it("lists a test's data that names a moved file, and leaves it as written", () => {
    const root = repository(FILES)
    const summary = move({ root })
    expect(read(root, 'packages/core/tests/sessions/sessions.test.ts')).toContain("'packages/core/src/Sessions.ts'")
    expect(read(root, '.github/scripts/test_count.py')).toBe(FILES['.github/scripts/test_count.py'])
    expect(summary.unresolved).toEqual([
      expect.stringMatching(/^\.github\/scripts\/test_count\.py:1: packages\/core\/src\/Sessions\.ts is data/),
      expect.stringMatching(/^packages\/core\/tests\/sessions\/sessions\.test\.ts:4: packages\/core\/src\/Sessions\.ts is data/),
      expect.stringMatching(
        /^packages\/core\/tests\/sessions\/sessions\.test\.ts:5: \.\/Sessions is data .* names packages\/core\/src\/Sessions\.ts/,
      ),
    ])
  })

  it('changes nothing when it runs again', () => {
    const root = repository(FILES)
    move({ root })
    git(root, 'add', '-A')
    git(root, 'commit', '-q', '-m', 'Moved')
    const again = move({ root })
    expect(again).toMatchObject({ refused: [], moved: [], imports: 0, references: 0, rewritten: [] })
    expect(again.done).toBe(6)
    expect(git(root, 'status', '--porcelain')).toBe('')
    expect(report(again)).toContain('Nothing to move.')
  })

  it('says what it would do in a dry run, and changes nothing', () => {
    const root = repository(FILES)
    const summary = move({ root, dryRun: true })
    expect(summary.moved).toHaveLength(7)
    expect(summary.imports).toBeGreaterThan(5)
    expect(git(root, 'status', '--porcelain')).toBe('')
    expect(report(summary)).toContain('Would move 7 files')
  })

  it('refuses a move onto a file that is there, or two files to one place, and moves nothing', () => {
    const root = repository({
      ...FILES,
      'scripts/structure/moves/core.json': json({
        moves: {
          'packages/core/src/turns.ts': 'packages/other/src/index.ts',
          'packages/core/src/Sessions.ts': 'packages/core/src/one.ts',
          'packages/core/src/Main.ts': 'packages/core/src/one.ts',
          'packages/core/src/base.css': 'packages/core/src/ui',
        },
      }),
    })
    const summary = move({ root })
    expect(summary.refused).toEqual([
      'packages/core/src/turns.ts would go onto packages/other/src/index.ts, which is there',
      'packages/core/src/Sessions.ts and packages/core/src/Main.ts both go to packages/core/src/one.ts',
      'packages/core/src/base.css would go onto packages/core/src/ui, which is a folder',
    ])
    expect(git(root, 'status', '--porcelain')).toBe('')
    expect(report(summary)).toMatch(/^Refused, and nothing moved:/)
  })

  it("refuses a mapping it can't read, and names that differ only in case", () => {
    const root = repository({
      ...FILES,
      'scripts/structure/moves/core.json': json({
        moves: {
          'packages/core/src/turns.ts': 'packages/other/src/main.ts',
          '../outside.ts': 'inside.ts',
          'packages/core/src/cli/': 'packages/core/src/commands.ts',
        },
      }),
      'scripts/structure/moves/broken.json': '{ "moves": ',
      'scripts/structure/moves/listed.json': json({ moves: ['packages/core/src/turns.ts'] }),
      'scripts/structure/moves/other.json': json({ moves: { 'packages/core/src/turns.ts': 'packages/core/src/sessions/turns.ts' } }),
    })
    const summary = move({ root })
    // On a Mac or Windows, the file that differs only in case is there too, and says so.
    expect(summary.refused).toEqual(
      expect.arrayContaining([
        expect.stringMatching(/^scripts\/structure\/moves\/broken\.json can't be read/),
        "scripts/structure/moves/core.json: ../outside.ts → inside.ts isn't a move from the root to the root, with forward slashes",
        'scripts/structure/moves/core.json: packages/core/src/cli/ → packages/core/src/commands.ts moves a folder to a file, or a file to a folder',
        'scripts/structure/moves/listed.json has no "moves" object',
        'packages/core/src/turns.ts goes to packages/other/src/main.ts in scripts/structure/moves/core.json, and to packages/core/src/sessions/turns.ts in scripts/structure/moves/other.json',
        "packages/other/src/Main.ts and packages/other/src/main.ts differ only in case, which a Mac or Windows checkout can't hold apart",
      ]),
    )
    expect(git(root, 'status', '--porcelain')).toBe('')
  })

  it('refuses a folder renamed in case alone, whole or file by file, and says why', () => {
    const root = repository({
      ...FILES,
      'scripts/structure/moves/core.json': json({
        moves: {
          'packages/core/src/cli/': 'packages/core/src/Cli/',
          'packages/core/src/ui/Card.tsx': 'packages/core/src/UI/Card.tsx',
          'packages/core/src/ui/Card.module.css': 'packages/core/src/UI/Card.module.css',
          'packages/core/src/Main.ts': 'packages/core/src/main.ts',
        },
      }),
    })
    const summary = move({ root })
    const why = 'a change of case alone: a checkout on a Mac or on Windows keeps the folder as it was'
    expect(summary.refused).toEqual([
      expect.stringContaining(`packages/core/src/ui/ would become packages/core/src/UI/, ${why}`),
      expect.stringContaining(`packages/core/src/cli/ would become packages/core/src/Cli/, ${why}`),
    ])
    expect(git(root, 'status', '--porcelain')).toBe('')
  })

  it('reads the mappings it is given, and only those', () => {
    const root = repository({
      ...FILES,
      'elsewhere.json': json({
        moves: { 'packages/core/src/base.css': 'packages/core/src/look/base.css', 'packages/core/src/gone/': 'packages/core/src/away/' },
      }),
    })
    const summary = move({ root, mappings: ['elsewhere.json'] })
    expect(summary.moved).toEqual([['packages/core/src/base.css', 'packages/core/src/look/base.css']])
    expect(summary.gone).toEqual(['packages/core/src/gone/'])
    expect(read(root, 'packages/core/src/ui/Card.module.css')).toContain("composes: base from '../look/base.css';")
  })

  it('says the names it left, each at its first three places', () => {
    const at = (line: number) => ({ name: 'kit.ts', at: `docs/guide.md:${line}`, could: ['packages/a/kit.ts', 'packages/b/kit.ts'] })
    const summary = {
      dryRun: false,
      refused: [],
      moved: [['packages/a/src/Kit.ts', 'packages/a/src/kit/kit.ts'] as const],
      caseOnly: 0,
      done: 0,
      gone: [],
      imports: 1,
      references: 0,
      rewritten: ['packages/a/src/index.ts'],
      unresolved: ['packages/a/src/index.ts:3: a regular expression names Kit.ts, which moved: check it by hand'],
      ambiguous: [at(1), at(2), at(3), at(4), { name: 'index.ts', at: 'README.md:1', could: ['a/index.ts', 'b/index.ts'] }],
    }
    expect(report(summary).split('\n')).toEqual([
      'Moved 1 file.',
      'Rewrote 1 import and 0 other references, in 1 file.',
      "Couldn't rewrite 1 reference; look at each by hand:",
      '  packages/a/src/index.ts:3: a regular expression names Kit.ts, which moved: check it by hand',
      '2 names in prose could be more than one file, so they were left as they were:',
      '  kit.ts, at docs/guide.md:1, docs/guide.md:2, docs/guide.md:3 and 1 more: packages/a/kit.ts, packages/b/kit.ts',
      '  index.ts, at README.md:1: a/index.ts, b/index.ts',
    ])
  })
})

describe('the command', () => {
  let out: Array<string> = []
  let errors: Array<string> = []
  beforeEach(() => {
    out = []
    errors = []
    vi.spyOn(process.stdout, 'write').mockImplementation((chunk) => {
      out.push(String(chunk))
      return true
    })
    vi.spyOn(console, 'error').mockImplementation((line: unknown) => void errors.push(String(line)))
  })
  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('moves by the mappings it is given, and says how to retitle the flaky issues whose test moved', () => {
    const root = repository({
      ...FILES,
      'elsewhere.json': json({ moves: { 'packages/core/tests/sessions.test.ts': 'packages/core/tests/sessions/sessions.test.ts' } }),
    })
    const args = ['--dry-run', '--issues', join(root, 'elsewhere.json')]
    const issues = () => [
      { number: 7, title: 'Flaky: packages/core/tests/sessions.test.ts › starts' },
      { number: 8, title: 'Main is red' },
    ]
    expect(command(args, root, issues)).toBe(true)
    expect(out.join('')).toContain('Would move 1 file.')
    expect(out.join('')).toContain(
      'Retitle these flaky issues, so their quarantines find their tests:\n  gh issue edit 7 --title "Flaky: packages/core/tests/sessions/sessions.test.ts › starts"\n',
    )
    expect(command(args, root, () => [])).toBe(true)
    expect(out.at(-1)).toBe('No open flaky issue names a moved test.\n')
    // Issues it can't read are said, and the run stands.
    const unread = () => {
      throw new Error('gh: not logged in')
    }
    expect(command(args, root, unread)).toBe(true)
    expect(errors).toEqual(["The flaky issues couldn't be read with gh: gh: not logged in"])
    expect(git(root, 'status', '--porcelain')).toBe('')
  })

  it('reads every mapping there is where none is named, and fails where the run was refused', () => {
    const root = repository({ 'package.json': json({ name: 'bare' }), 'broken.json': '{' })
    expect(command([], root)).toBe(true)
    expect(out).toEqual(['Nothing to move.\n'])
    expect(command([join(root, 'broken.json')], root)).toBe(false)
    expect(out.at(-1)).toMatch(/^Refused, and nothing moved:\n {2}- .*broken\.json can't be read/)
  })
})

describe("a moved test's flaky issue", () => {
  it('takes the title its quarantine finds the test by', () => {
    const issues = [
      { number: 7, title: 'Flaky: packages/core/tests/sessions.test.ts › starts › again' },
      { number: 8, title: 'Flaky: packages/core/tests/turns.test.ts › ends' },
      { number: 9, title: 'Main is red' },
    ]
    expect(retitled(issues, [['packages/core/tests/sessions.test.ts', 'packages/core/tests/sessions/sessions.test.ts']])).toEqual([
      { number: 7, title: 'Flaky: packages/core/tests/sessions/sessions.test.ts › starts › again' },
    ])
  })
})

describe("the mover's paths", () => {
  it('reads a path from the root, the root itself as nothing', () => {
    expect(['a/./b/../c/', '.', './', 'a'].map(clean)).toEqual(['a/c', '', '', 'a'])
    expect(extensionOf('a/b.d.ts')).toBe('.d.ts')
    expect(extensionOf('a/Card.module.css')).toBe('.module.css')
    expect(extensionOf('Makefile')).toBe('')
  })

  it('expands braces, nested too, and joins alternatives where a name or an extension starts', () => {
    expect(expandBraces('a/{b,c{d,e}}/f.ts')).toEqual(['a/b/f.ts', 'a/cd/f.ts', 'a/ce/f.ts'])
    expect(expandBraces('a/}b{.ts')).toEqual(['a/}b{.ts'])
    expect(joinBraces(['a/one.ts', 'a/one.ts'])).toBe('a/one.ts')
    expect(joinBraces(['a/one.ts', 'a/two.ts'])).toBe('a/{one,two}.ts')
    expect(joinBraces(['src/a', 'src/b'])).toBe('src/{a,b}')
    expect(joinBraces(['xab', 'yab'])).toBe('{xab,yab}')
    expect([balanced('{a}'), balanced('}{'), balanced('{a')]).toEqual([true, false, false])
  })

  it("reads a glob as a shell does, and one it can't read as matching nothing", () => {
    const matches = (glob: string, path: string) => globTest(glob).test(path)
    expect(matches('a/**/c.ts', 'a/c.ts')).toBe(true)
    expect(matches('a/**/c.ts', 'a/b/b/c.ts')).toBe(true)
    expect(matches('a/**', 'a/b/c.ts')).toBe(true)
    expect(matches('a/*.ts', 'a/b/c.ts')).toBe(false)
    expect(matches('a/?.ts', 'a/b.ts')).toBe(true)
    expect(matches('a/[!b].ts', 'a/b.ts')).toBe(false)
    expect(matches('a/[bc].ts', 'a/c.ts')).toBe(true)
    expect(matches('a/{b,c}.ts', 'a/c.ts')).toBe(true)
    expect(matches('a/{b.ts', 'a/{b.ts')).toBe(true)
    expect(matches('a/[z-a].ts', 'a/z.ts')).toBe(false)
    expect([globFolder('*.ts'), globFolder('a/b/*.ts'), globFolder('a/{b,c}/d.ts')]).toEqual(['', 'a/b', 'a'])
  })

  it('resolves a specifier as a bundler does, and writes one back as it was written', () => {
    const tree = treeOf(['a/b.ts', 'a/c.tsx', 'a/d.mts', 'a/e/index.ts', 'a/f.json', 'a/g/h.css'])
    expect(resolve(tree, 'a/b.ts')).toEqual({ target: 'a/b.ts', how: 'exact' })
    expect(resolve(tree, 'a/c')).toEqual({ target: 'a/c.tsx', how: 'extension' })
    expect(resolve(tree, 'a/c.jsx')).toEqual({ target: 'a/c.tsx', how: 'script' })
    expect(resolve(tree, 'a/d.mjs')).toEqual({ target: 'a/d.mts', how: 'script' })
    expect(resolve(tree, 'a/f.js')).toBeUndefined()
    expect(resolve(tree, 'a/e')).toEqual({ target: 'a/e/index.ts', how: 'index' })
    expect(resolve(tree, 'a/g')).toEqual({ target: 'a/g', how: 'folder' })
    expect(resolve(tree, 'a/none')).toBeUndefined()
    expect(specifier('a', 'exact', 'a/x/b.ts', './b.ts')).toBe('./x/b.ts')
    expect(specifier('a', 'extension', 'b/c.tsx', './c')).toBe('../b/c')
    expect(specifier('a', 'script', 'a/x/c.tsx', './c.jsx')).toBe('./x/c.jsx')
    expect(specifier('a', 'index', 'a/x/index.ts', './e')).toBe('./x')
    expect(specifier('a', 'index', 'a/x/main.ts', './e')).toBe('./x/main')
    expect(specifier('a/x', 'folder', 'a', '../')).toBe('../')
    expect(specifier('a', 'folder', 'a/g', './g/')).toBe('./g/')
    expect(specifier('a', 'folder', 'a', './')).toBe('./')
  })
})

/** The moves of a tree of `files` that `moved` says, with the folders it says moved whole, as the mover plans them. */
const movesOf = (
  files: ReadonlyArray<string>,
  moved: Readonly<Record<string, string>>,
  folders: ReadonlyArray<readonly [string, string]> = [],
): Moves => {
  const map = new Map(Object.entries(moved))
  return { files: map, folders, before: treeOf(files), after: treeOf([...files.filter((file) => !map.has(file)), ...map.values()]) }
}

describe('what names a moved file, file by file', () => {
  const moves = movesOf(
    [
      'packages/core/package.json',
      'packages/core/index.html',
      'packages/core/src/main.ts',
      'packages/core/src/Sessions.ts',
      'packages/core/src/turns.ts',
      'packages/core/src/commands.ts',
      'packages/core/src/cli/index.ts',
      'packages/core/src/old/one.ts',
      'packages/core/src/base.css',
      'packages/core/src/ui/Card.tsx',
      'packages/core/src/ui/Card.module.css',
      'packages/core/src/GUIDE.md',
      'docs/guide.md',
    ],
    {
      'packages/core/src/Sessions.ts': 'packages/core/src/sessions/sessions.ts',
      'packages/core/src/turns.ts': 'packages/core/src/sessions/turns.ts',
      'packages/core/src/cli/index.ts': 'packages/core/src/commands/index.ts',
      'packages/core/src/old/one.ts': 'packages/core/src/new/one.ts',
      'packages/core/src/base.css': 'packages/core/src/styles/base.css',
      'packages/core/src/GUIDE.md': 'packages/core/docs/GUIDE.md',
    },
    [['packages/core/src/cli', 'packages/core/src/commands']],
  )
  const context = { moves, packages: ['packages/core', ''] }
  const rewritten = (path: string, lines: ReadonlyArray<string>) => rewrite(path, lines.join('\n'), context)

  it("rewrites a type's import, an import by require and one with a query, and leaves what it can't find", () => {
    const { text, imports, unresolved } = rewritten('packages/core/src/main.ts', [
      "type Session = import('./Sessions').Session",
      "import turns = require('./turns')",
      "import styles from './base.css?inline'",
      "import { nothing } from './nowhere'",
      'const page = await import(`./Sessions`)',
      "const absolute = '/packages/core/src/Sessions.ts'",
      "const cards = require('./ui/')",
      'const made = factory()(join(), path.join(root, name), /packages\\/core\\/src\\/main\\.ts/)',
      '/* Its turns are ./turns.ts. */',
    ])
    expect(text.split('\n')).toEqual([
      "type Session = import('./sessions/sessions').Session",
      "import turns = require('./sessions/turns')",
      "import styles from './styles/base.css?inline'",
      "import { nothing } from './nowhere'",
      'const page = await import(`./sessions/sessions`)',
      "const absolute = '/packages/core/src/Sessions.ts'",
      "const cards = require('./ui/')",
      'const made = factory()(join(), path.join(root, name), /packages\\/core\\/src\\/main\\.ts/)',
      '/* Its turns are ./sessions/turns.ts. */',
    ])
    expect([imports, unresolved]).toEqual([4, []])
  })

  it("lists what it can't rewrite in code: an index now beside a file of its name, a built path, a regular expression", () => {
    const { text, unresolved } = rewritten('packages/core/src/main.ts', [
      "import { cli } from './cli'",
      'const command = await import(`./cli/${name}.ts`)',
      'const here = new URL(`./${name}`, import.meta.url)',
      'const pattern = /packages\\/core\\/src\\/Sessions\\.ts/',
      "const parts = 'src/${name}/*.ts'",
    ])
    expect(text).toContain("import { cli } from './cli'")
    expect(unresolved).toEqual([
      "packages/core/src/main.ts:1: ./cli leads to packages/core/src/cli/index.ts, now packages/core/src/commands/index.ts, which ./commands doesn't reach",
      'packages/core/src/main.ts:2: builds a path from ./cli/…, which a move reaches: check it by hand',
      'packages/core/src/main.ts:3: builds a path from ./…, which a move reaches: check it by hand',
      'packages/core/src/main.ts:4: a regular expression names packages/core/src/Sessions.ts, which moved: check it by hand',
    ])
  })

  it("says a file it can't read as code, whose imports it didn't follow", () => {
    expect(rewritten('packages/core/src/main.ts', ["import { Sessions } from './Sessions'", 'const = 1']).unresolved).toEqual([
      "packages/core/src/main.ts:1: couldn't be read as code (Unexpected token): its imports weren't followed",
    ])
  })

  it("rewrites a path joined to the file's folder, and a glob's patterns, past the parts it can't read", () => {
    const { text, unresolved } = rewritten('packages/core/src/main.ts', [
      "const commands = join(import.meta.dirname, 'cli', name)",
      "const pages = import.meta.glob(['./cli/*.ts', './ui/*.tsx'])",
      "const here = [join(import.meta.dirname, name), join(import.meta.dirname, 'nowhere'), join(import.meta.dirname, 'old')]",
      "const all = [import.meta.glob(patterns), import.meta.glob('./*.ts'), import.meta.glob('*.ts')]",
    ])
    expect(text.split('\n')).toEqual([
      "const commands = join(import.meta.dirname, 'commands', name)",
      "const pages = import.meta.glob(['./commands/*.ts', './ui/*.tsx'])",
      "const here = [join(import.meta.dirname, name), join(import.meta.dirname, 'nowhere'), join(import.meta.dirname, 'old')]",
      "const all = [import.meta.glob(patterns), import.meta.glob('./*.ts'), import.meta.glob('*.ts')]",
    ])
    expect(unresolved).toEqual([
      'packages/core/src/main.ts:3: old names packages/core/src/old/, whose files have all moved',
      'packages/core/src/main.ts:4: *.ts matches other files after the moves: not packages/core/src/sessions/sessions.ts, not packages/core/src/sessions/turns.ts',
    ])
  })

  it("rewrites CSS's imports and urls, past a picture written in place, and its comments", () => {
    const { text, unresolved } = rewritten('packages/core/src/ui/Card.module.css', [
      "@import '../base.css';",
      '.card { background: url(data:image/png;base64,AAAA); mask: url("../base.css"); }',
      '@import "../old/";',
      "/* Its colours are ../base.css's. */",
    ])
    expect(text.split('\n')).toEqual([
      "@import '../styles/base.css';",
      '.card { background: url(data:image/png;base64,AAAA); mask: url("../styles/base.css"); }',
      '@import "../old/";',
      "/* Its colours are ../styles/base.css's. */",
    ])
    expect(unresolved).toEqual(['packages/core/src/ui/Card.module.css:3: ../old/ names packages/core/src/old/, whose files have all moved'])
  })

  it("rewrites JSON's paths and its words, but not a string it would have to unescape", () => {
    const { text } = rewritten('packages/core/package.json', [
      '{',
      '  "main": "./src/Sessions.ts",',
      '  "description": "Reads src/turns.ts, the turns",',
      '  "windows": "src\\\\Sessions.ts"',
      '}',
    ])
    expect(text.split('\n')).toEqual([
      '{',
      '  "main": "./src/sessions/sessions.ts",',
      '  "description": "Reads src/sessions/turns.ts, the turns",',
      '  "windows": "src\\\\Sessions.ts"',
      '}',
    ])
  })

  it("rewrites HTML's sources and links, from its folder or its package's, and leaves another site's", () => {
    const { text, unresolved } = rewritten('packages/core/index.html', [
      '<script type="module" src="./src/Sessions.ts"></script>',
      '<link rel="stylesheet" href="/src/base.css">',
      '<a href="https://example.com/src/Sessions.ts">There</a> <a href="#top">Top</a> <a href="./src/old/">Old</a>',
    ])
    expect(text.split('\n')).toEqual([
      '<script type="module" src="./src/sessions/sessions.ts"></script>',
      '<link rel="stylesheet" href="/src/styles/base.css">',
      '<a href="https://example.com/src/Sessions.ts">There</a> <a href="#top">Top</a> <a href="./src/old/">Old</a>',
    ])
    expect(unresolved).toEqual(['packages/core/index.html:3: ./src/old/ names packages/core/src/old/, whose files have all moved'])
  })

  it("rewrites a workflow's globs, one that leaves files out too, and lists one that would match others", () => {
    const { text, unresolved } = rewritten('.github/workflows/core.yml', [
      "paths: ['!packages/core/src/cli/**', 'packages/core/{src/cli,nowhere}/*.ts', 'packages/elsewhere/**']",
      "include: ['packages/core/src/*.ts']",
      'See packages/core/src/old/ for what was.',
      "Runs packages/core/src/cli/, packages/core/{src/cli,README.md} and '*.md', not https://example.com/packages/core/src/Sessions.ts or .nvmrc.json.",
    ])
    expect(text.split('\n')).toEqual([
      "paths: ['!packages/core/src/commands/**', 'packages/core/{src/commands,nowhere}/*.ts', 'packages/elsewhere/**']",
      "include: ['packages/core/src/*.ts']",
      'See packages/core/src/old/ for what was.',
      "Runs packages/core/src/commands/, packages/core/{src/commands,README.md} and '*.md', not https://example.com/packages/core/src/Sessions.ts or .nvmrc.json.",
    ])
    expect(unresolved).toEqual([
      '.github/workflows/core.yml:2: packages/core/src/*.ts matches other files after the moves: not packages/core/src/sessions/sessions.ts, not packages/core/src/sessions/turns.ts',
      '.github/workflows/core.yml:3: packages/core/src/old/ names packages/core/src/old/, whose files have all moved',
    ])
  })
})

describe('what names a moved file, from a file that moved too', () => {
  const moves = movesOf(
    [
      'packages/core/package.json',
      'packages/core/src/Sessions.ts',
      'packages/core/src/main.ts',
      'packages/core/src/ui/Card.tsx',
      'packages/core/src/GUIDE.md',
      'packages/core/tests/fixtures/paths.json',
    ],
    {
      'packages/core/src/Sessions.ts': 'packages/core/src/sessions/sessions.ts',
      'packages/core/src/GUIDE.md': 'packages/core/docs/GUIDE.md',
    },
  )
  const context = { moves, packages: ['packages/core', ''] }

  it("rewrites a moved guide's links to what stayed, from where it is now", () => {
    const { text } = rewrite('packages/core/src/GUIDE.md', 'See [the card](ui/Card.tsx) and [its folder](./ui/).', context)
    expect(text).toBe('See [the card](../src/ui/Card.tsx) and [its folder](../src/ui/).')
  })

  it("rewrites a glob from a moved file's folder, and lists what it would match then", () => {
    const { text, unresolved } = rewrite('packages/core/src/Sessions.ts', "const all = import.meta.glob('*.ts')", context)
    expect(text).toBe("const all = import.meta.glob('../*.ts')")
    expect(unresolved).toEqual([
      'packages/core/src/sessions/sessions.ts:1: *.ts matches other files after the moves: not packages/core/src/sessions/sessions.ts',
    ])
  })

  it("lists a test's data that names a moved file, as JSON too", () => {
    const { text, unresolved } = rewrite('packages/core/tests/fixtures/paths.json', '{ "file": "packages/core/src/Sessions.ts" }', context)
    expect(text).toBe('{ "file": "packages/core/src/Sessions.ts" }')
    expect(unresolved).toEqual([
      'packages/core/tests/fixtures/paths.json:1: packages/core/src/Sessions.ts is data in a test, a story or a fixture: left as written, now packages/core/src/sessions/sessions.ts',
    ])
  })
})
