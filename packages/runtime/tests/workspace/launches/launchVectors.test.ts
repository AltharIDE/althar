import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'

import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'

import { composeOf, workOf } from '../../../src/kit/machine/machine'
import { lineOf, runOf } from '../../../src/kit/machine/runCommand'
import { endingLine, exitCodeIn, printedMore, readable, servingAt, uncoloured } from '../../../src/workspace/launches/leftRunning'
import { endedHow, runSpec } from '../../../src/workspace/launches/runProcess'

/*
 * What a run is started as, and what is read from what it prints, for the Rust to make the same of it
 * (apps/runtime/crates/place/tests/launches.rs).
 */

const FILE = new URL('../../../../../apps/runtime/crates/place/tests/vectors/launches.json', import.meta.url)
const { kept, vector: held } = vectors(FILE)

/** As it goes out: half of a character, where a text is cut in one, is said as the mark for what can't be. */
const vector = (name: string, input: unknown, output: unknown) =>
  held(
    name,
    input,
    JSON.parse(
      JSON.stringify(output, (_, value: unknown) => (typeof value === 'string' ? value.replace(/\p{Surrogate}/gu, '\ufffd') : value)),
    ),
  )

const ESC = '\u001b'
const PLATFORMS = ['darwin', 'linux', 'win32'] as const
const REPORT = 'dist/assets/shared-BHOM6s1t.js   4,889.30 kB │ gzip: 1,220.43 kB │ map: 20,000 kB'

/** A text said by its parts, each as many times as it comes. */
type Parts = ReadonlyArray<readonly [text: string, times: number]>
const whole = (parts: Parts) => parts.map(([text, times]) => text.repeat(times)).join('')

/** A long text by its length and its ends. */
const short = (text: string | null) =>
  text === null || text.length <= 600 ? text : { length: text.length, start: text.slice(0, 41), end: text.slice(-41) }

/** Outputs as programs print them, and as they come at the edges of what is read. */
const PRINTED: Readonly<Record<string, string | Parts>> = {
  nothing: '',
  'a coloured server': `  ${ESC}[32mVITE${ESC}[39m ready\n  ➜  Local:   ${ESC}[36mhttp://localhost:${ESC}[1m5173${ESC}[22m/${ESC}[39m\n`,
  'every address of version 6': 'Serving HTTP on :: port 8000 (http://[::]:8000/) ...',
  'every address of version 4': 'Serving HTTP on 0.0.0.0 port 8000 (http://0.0.0.0:8000/) ...',
  'its own address of version 6': 'on http://[::1]:4000/a?b=1#c, now',
  'a name under localhost': 'Ready on https://app.localhost:4443/admin.',
  'two addresses': 'http://127.0.0.1:3000 and http://localhost:3001/',
  'a quoted address': 'open "http://localhost:3000/a b" or `http://localhost:3001`',
  'addresses elsewhere': '  ➜  Network: http://192.168.1.20:5173/\nfetching https://registry.npmjs.org/',
  'a name that only starts so': 'http://localhostile:3000/ http://notlocalhost/',
  'a port of one digit': 'http://localhost:8/',
  'an exit code': 'error: Port 5173 is in use\n[exited with code 1]\n',
  'an exit code below nothing': '[exited with code -4]  \n\n',
  'an exit code before more': '[exited with code 1]\nand then more',
  'an error before noise': `Error: Port 5173 is already in use\n${REPORT}\n`,
  'a coloured error': `${ESC}[31mError: boom${ESC}[39m\nshutting down\n`,
  'a report alone': `building…\n${REPORT}\n`,
  'a summary that went well': 'Found 0 errors.\n',
  'a build that went well': `compiling\n✓ built in 2.41s\n${REPORT}\n`,
  'a warning that went well': 'warning: cannot find cache\nfailed to fetch, retried\n✓ ready in 1.2s\n',
  'a long error': [
    ['Error: ', 1],
    ['x', 500],
    ['\n', 1],
  ],
  'an error of long characters': [
    ['Error: ', 1],
    ['😀', 150],
    ['\n', 1],
  ],
  'not only English': 'Fehler: Datei nicht gefunden – 日本語 ✗ failed\r\n',
  'an error far back': [
    ['fatal: gone\n', 1],
    ['still going\n', 45],
  ],
  rules: '=====\n- - -\n~~~~\n┌──┐\n│ failed │\n',
  'one long line': [['y', 20_000]],
  'a long line, then a last': [
    ['x', 20_000],
    ['\nlast line\n', 1],
  ],
  'exactly as much as is kept': [
    ['z', 16_379],
    ['\nend\n', 1],
  ],
  'long characters cut': [
    ['a', 1],
    ['😀', 9_000],
    ['\nend 😀\n', 1],
  ],
}

const PACKAGE = (scripts: Record<string, string>, more: object = {}) =>
  JSON.stringify({ name: 'meridian', scripts, dependencies: { left: '1.0.0' }, ...more })

/** Repositories by what is in them, and where in them a run is asked for. */
const REPOSITORIES: ReadonlyArray<{ readonly name: string; readonly files: Readonly<Record<string, string>>; readonly within?: string }> = [
  { name: 'nothing', files: {} },
  { name: 'a dev script', files: { 'package.json': PACKAGE({ dev: 'vite' }), 'bun.lock': '{}' } },
  {
    name: 'one already installed',
    files: { 'package.json': PACKAGE({ start: 'node .' }), 'package-lock.json': '{}', 'node_modules/a/x': '' },
  },
  { name: 'no script that runs it', files: { 'package.json': PACKAGE({ build: 'tsc' }), 'pnpm-lock.yaml': '' } },
  { name: 'a Procfile', files: { Procfile: 'worker: x\nweb: node server.js\n' } },
  { name: 'a Makefile', files: { Makefile: 'serve:\n\tpython3 -m http.server\n' } },
  {
    name: 'a package inside',
    files: { 'package.json': PACKAGE({}, { workspaces: ['apps/*'] }), 'yarn.lock': '', 'apps/web/package.json': PACKAGE({ dev: 'next' }) },
    within: 'apps/web',
  },
]

const KEPT = [
  { command: null, setup: null },
  { command: 'make up', setup: null },
  { command: null, setup: './setup.sh' },
  { command: 'make up', setup: './setup.sh' },
]

// How a repository runs is read from folders of this computer's paths, which the vectors have as they are off Windows.
describe.skipIf(process.platform === 'win32')('runs, as vectors', () => {
  afterAll(kept)

  describe('what a run printed', () => {
    it.each(Object.entries(PRINTED))('reads %s', (name, said) => {
      const parts: Parts = typeof said === 'string' ? [[said, 1]] : said
      const text = whole(parts)
      const printed = printedMore('', text)
      vector(`printed: ${name}`, parts, {
        uncoloured: short(uncoloured(printed)),
        readable: short(readable(printed)),
        servingAt: servingAt(printed),
        exitCodeIn: exitCodeIn(printed),
        endingLine: [0, 1, 137, null].map((code) => endingLine(printed, code)),
        // Said on its stderr instead.
        endingLineSaid: [0, 1, null].map((code) => endingLine('one\ntwo\n', code, printed)),
      })
    })

    it('keeps the end of what comes a little at a time', () => {
      const parts: Parts = Array.from({ length: 700 }, (_, at) => [`${at} é😀`, at % 40] as const)
      vector('printed a little at a time', parts, short(parts.reduce((printed, more) => printedMore(printed, whole([more])), '')))
    })
  })

  describe('what a run is started as', () => {
    it('says whose work it is, and the stack its folder names', () => {
      const works = [
        { kind: 'run', projectId: 'prj_1', taskId: null },
        { kind: 'run', projectId: 'prj_1', taskId: 'task_1' },
      ] as const
      vector('whose work', works, works.map(workOf))
      const folders = [
        '/home/ada/.althar/worktrees/meridian-api/fix-login',
        'C:\\Users\\Ada\\worktrees\\Meridian API\\Fix.Login_2\\',
        '//_-Ünïcode//--task--',
        'one',
        '/',
        '',
        '/a/😀',
        '/İstanbul/x',
      ]
      vector('stacks', folders, folders.map(composeOf))
    })

    it('is its line, run by the system’s shell', () => {
      const lines = ['bun run dev', '(bun install) && bun run dev', 'echo "a b" \'c\' %PATH% & dir']
      const asked = lines.flatMap((line) => PLATFORMS.map((platform) => ({ line, platform })))
      vector(
        'how a line is started',
        asked,
        asked.map(({ line, platform }) => runSpec(line, { ALTHAR_WORK: 'run:prj_1' }, platform)),
      )
    })

    it('says how it ended', () => {
      const codes = [0, 1, 128, 129, 130, 134, 135, 138, 139, 140, 143, 158, 159, 160, 255, 0xbfffffff, 0xc0000005, 0xc000013a, null]
      const signals = ['SIGTERM', 'SIGKILL', 'SIGSEGV', 'SIGABRT', 'SIGSYS'] as const
      const asked = [...codes.map((code) => ({ code, signal: null })), ...signals.map((signal) => ({ code: null, signal }))]
      for (const platform of PLATFORMS)
        vector(
          `how it ended on ${platform}`,
          asked,
          asked.map((exit) => endedHow(exit, platform)),
        )
    })
  })

  describe('how a repository runs', () => {
    it.each(REPOSITORIES)('reads $name', ({ name, files, within }) => {
      const root = mkdtempSync(join(tmpdir(), 'althar-launch-vectors-'))
      for (const [path, text] of Object.entries(files)) {
        mkdirSync(dirname(join(root, path)), { recursive: true })
        writeFileSync(join(root, path), text)
      }
      const folder = within === undefined ? root : join(root, within)
      vector(
        `runs: ${name}`,
        { files, within: within ?? null, kept: KEPT },
        PLATFORMS.map((platform) =>
          KEPT.map((kept) => {
            const run = runOf(kept, folder, root, platform)
            return run === null ? null : { ...run, line: lineOf(run) }
          }),
        ),
      )
      rmSync(root, { recursive: true, force: true })
    })
  })
})
