import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'

import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'

import { installedIn } from '../../../src/kit/machine/runCommand'
import { filesNamed } from '../../../src/workspace/launches/keptRuns'
import { type SetUp, lastLinesOf, lineOf, shellFor, shownOf, toldOf } from '../../../src/workspace/launches/setups'
import { tornWords } from '../../../src/workspace/launches/teardowns'

/*
 * A task's folder set up and torn down, as far as words and lines go, the packages a checkout has installed, and the files a
 * kept run names, for the Rust to make the same of them (apps/runtime/crates/place/tests/setups/main.rs).
 */

const FILE = new URL('../../../../../apps/runtime/crates/place/tests/vectors/setups.json', import.meta.url)
const { kept, vector } = vectors(FILE)

const ESC = '\u001b'
const PLATFORMS = ['darwin', 'linux', 'win32'] as const

const PRINTED: ReadonlyArray<string> = [
  '',
  '\n\r\n  \n',
  'one\r\ntwo  \nthree\t\n\n',
  `${ESC}[31mError${ESC}[39m: no lockfile\n`,
  'Progress 1%\rProgress 50%\rProgress 100%\nDone in 2s\n',
  'half a line\r',
  Array.from({ length: 30 }, (_, at) => `line ${at}`).join('\n'),
  `${'é'.repeat(5_000)}\nthe end 😀`,
  `DB_${ESC}[31mPASSWORD=made-up${ESC}[39m\nready`,
]

/** Repositories by what is in them, and where in them a setup runs. */
const REPOSITORIES: ReadonlyArray<{ readonly name: string; readonly files: Readonly<Record<string, string>>; readonly within?: string }> = [
  { name: 'nothing', files: {} },
  { name: 'no lockfile', files: { 'package.json': '{}' } },
  { name: 'a lockfile alone', files: { 'bun.lock': '' } },
  { name: 'one whose install starts over', files: { 'package.json': '{}', 'package-lock.json': '{}' } },
  {
    name: 'workspaces',
    files: {
      'package.json': JSON.stringify({ workspaces: ['apps/*', 'packages/ui', 'packages/gone', '!apps/old', '../other', 7, 'apps/web'] }),
      'bun.lock': '',
      'apps/web/package.json': '{}',
      'apps/api/package.json': '{}',
      'apps/notes/readme.md': '',
      'packages/ui/package.json': '{}',
    },
  },
  {
    name: 'Yarn’s workspaces',
    files: { 'package.json': JSON.stringify({ workspaces: { packages: ['libs/**'] } }), 'yarn.lock': '', 'libs/a/package.json': '{}' },
  },
  {
    name: 'a folder with a lockfile of its own',
    files: { 'package.json': '{}', 'bun.lock': '', 'web/package.json': '{}', 'web/pnpm-lock.yaml': '', 'web/bun.lock': '' },
    within: 'web',
  },
  { name: 'a folder under the root’s lockfile', files: { 'pnpm-lock.yaml': '', 'web/package.json': '{}' }, within: 'web' },
]

const NAMED: ReadonlyArray<readonly [command: string, within: string | null]> = [
  ['bun run dev', null],
  ['cd apps/web && ./node_modules/.bin/vite --config vite.lab.config.ts --port=4123', null],
  ['cd "apps/web lab"; node \'scripts/a b.mjs\' one\\ two.ts', null],
  ['python3 -m http.server 8000 --bind 127.0.0.1', null],
  ['open http://localhost:3000/a.html', null],
  ['node scripts/serve.mjs > logs/run.log 2>&1', 'tools'],
  ['node a.js 2>err.log <in.txt >>out.txt', null],
  ['PORT=3000 CONFIG="lab/x.ts" vp dev --config=lab/y.ts -c z.json', null],
  ['cd /srv/data && node serve.js; cd ..; cd more && ls a.txt', null],
  ['cd .. && ls', 'apps/web'],
  ['cd ../.. && ls', 'apps/web'],
  ['cd ../../.. && ls x/y', 'apps/web'],
  ['cd', null],
  ['cd "$HOME"', null],
  ['node "$CONFIG"', null],
  ['node lab/*.ts', null],
  ['node "a\\"b.ts" "c\\$d.ts" \'$e.ts\'', null],
  ["echo 'never closed", null],
  ['echo "never closed', null],
  ['node @scope/pkg ~/x.ts ../out.ts ./in/../b.ts .hidden/c -x/y', null],
  ['a.sh && b.sh || c.sh | d.sh & e.sh', null],
  ["'' x.ts ''>y.ts", null],
  ['node b.ts B.ts a.ts é.ts a.ts trailing\\', null],
]

// What a checkout has installed is read from folders of this computer's paths, which the vectors have as they are off Windows.
describe.skipIf(process.platform === 'win32')('setups, as vectors', () => {
  afterAll(kept)

  it('says what runs, and as which line', () => {
    const all = [[], ['bun install'], ['bun install', 'bun run build:db\nexit 3', 'echo "a" && b']]
    vector(
      'commands as one line',
      all,
      all.map((commands) => PLATFORMS.map((platform) => lineOf(commands, platform))),
    )
    const recorded = [
      { copy: ['.env', 'config/local.json'], commands: [] },
      { copy: ['.env'], commands: ['bun install', 'make db'] },
    ]
    vector('what is shown', recorded, recorded.map(shownOf))
    const shells = [null, '/bin/zsh', '/usr/local/bin/bash', '/usr/bin/fish', 'zsh', '/bin/', '']
    vector(
      'the shell',
      shells,
      shells.map((shell) => PLATFORMS.map((platform) => shellFor('echo "a b"\nmake', platform, shell ?? undefined))),
    )
  })

  it('keeps the end of what one printed', () => {
    vector('last lines', PRINTED, PRINTED.map(lastLinesOf))
  })

  it('says how a teardown went', () => {
    const ran = [
      { code: 3, timedOut: false, started: true },
      { code: null, timedOut: true, started: true },
      { code: null, timedOut: false, started: false },
      { code: null, timedOut: false, started: true },
    ]
    vector(
      'torn',
      ran,
      ran.map((one) => [tornWords('The shop', one), tornWords('The shop', one, 'the worker')]),
    )
  })

  it('tells the lead how it went, and what to do about it', () => {
    const at = '2026-10-11T10:00:00.000Z'
    const ends: ReadonlyArray<Omit<SetUp, 'at'>> = [
      { command: 'bun install', code: 0, timedOut: false, last: 'Done' },
      { command: 'bun install', code: 3, timedOut: false, last: 'one\ntwo' },
      { command: 'bun install', code: null, timedOut: true, last: null, missing: ['.env'] },
      { command: 'bun install', code: null, timedOut: false, last: null },
      { command: 'Copy .env, config', code: 0, timedOut: false, last: 'Not in the checkout: .env', missing: ['.env', 'config'] },
      { command: null, code: null, timedOut: false, last: null },
    ]
    const each = ends.flatMap((setUp) =>
      [
        { recorded: false, checkout: '/code/web' },
        { recorded: true, byPerson: false, checkout: null },
        { recorded: true, byPerson: true, checkout: null },
        { recorded: false, checkout: '/code/web', worker: 'Studio' },
        { recorded: true, checkout: null, worker: 'Studio' },
      ].map((one) => ({ name: 'web', setUp: { at, ...setUp }, ...one })),
    )
    vector(
      'told',
      each,
      each.map((one) => [toldOf([one], false), toldOf([one, { ...one, name: 'api', checkout: null }], true)]),
    )
  })

  it.each(REPOSITORIES)('finds what is installed in $name', ({ name, files, within }) => {
    const root = mkdtempSync(join(tmpdir(), 'althar-setup-vectors-'))
    for (const [path, text] of Object.entries(files)) {
      mkdirSync(dirname(join(root, path)), { recursive: true })
      writeFileSync(join(root, path), text)
    }
    vector(`installed: ${name}`, { files, within: within ?? null }, installedIn(within === undefined ? root : join(root, within), root))
    rmSync(root, { recursive: true, force: true })
  })

  it('names the files a kept run needs', () => {
    vector(
      'files named',
      NAMED,
      NAMED.map(([command, within]) => filesNamed(command, within)),
    )
  })
})
