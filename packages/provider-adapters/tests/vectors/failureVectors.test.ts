import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'

import { vectors } from '@althar/testing/vectors'
import { describe, it } from '@effect/vitest'

import { classify, rawOf, resetTime, structuredFailure } from '../../src/failures/failures'
import { inRepository, localCauseOf, projectFolders, stillThere, strayIn } from '../../src/failures/localCause'
import { closingErrorLine, closingFailureOf, firstErrorLine, startFailureOf } from '../../src/failures/startFailure'
import { recorded } from '../../src/testing/recorded'

/*
 * What a failure is classed as and the words' facts, for the Rust to answer the same
 * (apps/runtime/crates/agents/tests/agents/vectors/failures.rs). The texts are the failure tests' own: every text those
 * files say, read from them, so a new one there is a case here.
 */

const FILE = new URL('../../../../apps/runtime/crates/agents/tests/vectors/failures.json', import.meta.url)

/** Every text a test file says in quotes, but for one with a part worked out. */
const textsOf = (name: string): ReadonlyArray<string> => {
  const source = readFileSync(new URL(`../failures/${name}`, import.meta.url), 'utf8').replace(/^\s*(?:\/\/|\/?\*).*$/gm, '')
  const said: Array<string> = []
  for (const [, single, double, back] of source.matchAll(/'((?:[^'\\\n]|\\.)*)'|"((?:[^"\\\n]|\\.)*)"|`((?:[^`\\]|\\.)*)`/g)) {
    const text = single ?? double ?? back ?? ''
    if (text === '' || text.includes('${')) continue
    said.push(
      text.replace(/\\(?:u([0-9a-fA-F]{4})|(.))/g, (_, code: string | undefined, one: string) =>
        code !== undefined ? String.fromCharCode(Number.parseInt(code, 16)) : one === 'n' ? '\n' : one === 't' ? '\t' : one,
      ),
    )
  }
  return said
}

const TEXTS = [
  ...new Set([
    ...['failures.test.ts', 'localCause.test.ts', 'startFailure.test.ts', 'startAnswers.test.ts'].flatMap(textsOf),
    'resets Oct 24, 3pm (Europe/Budapest)',
    'usage limit: back at 2026-13-45T10:00:00Z',
    'usage limit: reset after 99999999999999h',
    'usage limit: resets 2:30am (America/New_York)',
    'usage limit: resets Mar 28, 2:30am (Europe/Budapest)',
    'usage limit: resets 3pm (Not/AZone)',
    'usage limit: reset on February 31, 2027 at 3:05 PM',
    'usage limit: resets at 12:05 am EST',
    'usage limit: resets at 12 p.m.',
    'usage limit, resets Sept. 3rd at 1am',
    'usage limit: reset at 01-02 03:04 UTC',
    'usage limit: retry in 34.07s, 900ms and 2 weeks 3h',
    'usage limit until 2026-10-01T10:30+0200',
    'usage limit until 2026-10-01T10:30:00.123456Z',
    'usage limit: try again in 1 hour and 5 minutes',
    'İ usage limit 𝒳 resets 1pm',
    'Error: a\n   at x\n  line 4: b\nfatal:\n  details\n\nlast',
    'one\ntwo\nthree\nfour',
    'error:',
  ]),
]

// An autumn evening, a year's last, and the night the clocks go forward: past days, as the calendar doesn't matter to what is read.
const NOWS = ['2026-09-28T20:00:00.000Z', '2025-12-31T23:30:00.000Z', '2026-03-29T00:59:59.500Z'] as const

const ERRORS: ReadonlyArray<unknown> = [
  ...[-32000, -32602, -32601, -32010, -31001, -32002, -32603, 7].flatMap((code) => [
    { code, message: 'nope' },
    { code, message: 'Resource not found', data: { uri: 'file:///a.ts' } },
    { code, message: ' Internal error: ', data: { details: ' ', reason: ' quota exhausted ', cause: 'x' } },
  ]),
  { code: -32603, message: 'Internal error', data: 'usage limit reached' },
  { code: -32603, message: 'Internal error', data: '  ' },
  { code: -32603, message: 'Internal error', data: { errorKind: 1 } },
  { code: -32603, message: 'Internal error', data: ['timed out'] },
  { code: -32603, message: 'Internal error', data: null },
  { code: '7', message: 7, data: { '2': 'b', '1': 1e21, a: 'quota' } },
  { message: 'x'.repeat(10), data: { long: 'é𝒳'.repeat(3000) } },
  { message: 'only words' },
  { other: 'usage limit' },
  ['usage limit'],
  'connection reset: ECONNRESET',
  42,
  null,
  true,
  recorded.opencode.refused,
  recorded.opencode.serverError,
]

const METAS: ReadonlyArray<unknown> = [
  ...Object.values(recorded.claude).flatMap((one) => [('_meta' in one.retrying && one.retrying._meta) || null, one.ended._meta]),
  recorded.codex.waiting._meta,
  recorded.codex.local.retrying._meta,
  recorded.codex.local.ended._meta,
  recorded.codex.serverError.retrying._meta,
  recorded.codex.serverError.ended._meta,
  ...['limit', 'access', 'request', 'service', 'connection', 'internal', 4].flatMap((category) =>
    ['warning', 'error', 'other'].flatMap((severity) =>
      [[], ['retry'], ['new_session', 5], 'retry'].map((actions) => ({
        jetbrains: {
          air: {
            sessionFailure: { category, severity, actions, title: 'Reconnecting', details: '', reason: 'resets 3pm (Europe/Budapest)' },
          },
        },
      })),
    ),
  ),
  null,
  {},
  { jetbrains: { air: { sessionFailure: 'x' } } },
  { jetbrains: { air: [] } },
]

/** A worktree of a repository, and what stands in each. */
const FILES: Readonly<Record<string, string>> = {
  'main/.git/worktrees/one/commondir': '../..\n',
  'main/packages/a.ts': '',
  'one/.git': 'gitdir: ../main/.git/worktrees/one\n',
  'one/packages/ui/a.ts': '',
  'moved/.git': 'gitdir: /nowhere/at/all\n',
  'moved/deep/a.ts': '',
  'loose/a.ts': '',
}
const STRAYS = [
  'one/.codex',
  'one/packages/.claude',
  'main/.opencode',
  'main/.agents',
  'moved/.claude',
  'loose/.codex',
  'home/.codex/skills',
] as const

// Left out on Windows, whose own paths Node would read these made-up ones by.
describe.skipIf(process.platform === 'win32')('why an agent failed', () => {
  it('is what the vectors say', async () => {
    const { vector, kept } = vectors(FILE)
    const zone = process.env.TZ
    process.env.TZ = 'Europe/Budapest'
    try {
      for (const [index, text] of TEXTS.entries()) {
        const said = `text ${index}`
        for (const at of NOWS) vector(`${said}, at ${at}`, { what: 'reset', text, now: at }, resetTime(text, new Date(at)) ?? null)
        vector(
          said,
          { what: 'text', text, now: NOWS[0] },
          {
            thrown: classify(text, new Date(NOWS[0])),
            carried: classify({ code: -32603, message: 'Internal error', data: { details: text } }, new Date(NOWS[0])),
            start: startFailureOf(text) ?? null,
            signIn: startFailureOf(text, true) ?? null,
            started: startFailureOf(text, false, true) ?? null,
            first: firstErrorLine(text),
            closing: closingErrorLine(text),
            closed: closingFailureOf(text) ?? null,
            local: localCauseOf(text) ?? null,
          },
        )
      }
      for (const [index, error] of ERRORS.entries())
        vector(
          `error ${index}`,
          { what: 'error', error, now: NOWS[0] },
          { classed: classify(error, new Date(NOWS[0])), raw: rawOf(error) ?? null },
        )
      for (const [index, meta] of METAS.entries())
        vector(`report ${index}`, { what: 'report', meta, now: NOWS[0] }, structuredFailure(meta, new Date(NOWS[0])) ?? null)
    } finally {
      if (zone === undefined) delete process.env.TZ
      else process.env.TZ = zone
    }
    for (const stray of [undefined, ...STRAYS]) {
      const root = realpathSync(mkdtempSync(join(tmpdir(), 'althar-strays-')))
      try {
        const files = { ...FILES, ...(stray === undefined ? {} : { [stray]: '' }) }
        for (const [name, text] of Object.entries(files)) {
          mkdirSync(dirname(join(root, name)), { recursive: true })
          writeFileSync(join(root, name), text)
        }
        const within = (path: string | undefined) => path?.replace(root, '<root>') ?? null
        for (const folder of ['main/packages', 'one', 'one/packages/ui', 'moved/deep', 'loose'])
          for (const named of stray === undefined ? [undefined] : [undefined, stray, `${stray}/config.toml`]) {
            const path = join(root, named ?? 'one/packages')
            vector(
              `${folder}, with ${stray}, ${named} named`,
              { what: 'stray', files, folder, named: named ?? null },
              {
                strays: await Promise.all(
                  ['codex', 'claude-code', 'opencode', 'other'].map(async (agent) =>
                    within(await strayIn(agent, join(root, folder), named === undefined ? undefined : path)),
                  ),
                ),
                within: (await inRepository(join(root, folder), path)) ?? null,
                still: await Promise.all(
                  (['not_a_folder', 'is_a_folder', 'config'] as const).map(
                    async (kind) => (await stillThere({ kind, path, said: '' })) ?? null,
                  ),
                ),
              },
            )
          }
      } finally {
        rmSync(root, { recursive: true, force: true })
      }
    }
    vector('the folders each agent reads in a project', { what: 'folders' }, projectFolders)
    kept()
  })
})
