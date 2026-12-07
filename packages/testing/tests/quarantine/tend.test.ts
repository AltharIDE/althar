import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { describe, expect, test } from 'vite-plus/test'

import { titleOf } from '../../src/quarantine/flaky'
import { DAY, day, GRACE_ENDS, LANDED } from '../../src/quarantine/quarantine'
import { described, failedTwice, ownerOf, type Said, tend } from '../../src/quarantine/tend'

const ci = 'github-actions[bot]'
const at = (milliseconds: number) => new Date(milliseconds).toISOString()

describe('a broken test', () => {
  test('is one that failed on its retry twice in a day, by its issue’s comments', () => {
    const failed = (when: number, by = ci) => ({ at: at(when), by, body: "Failed, on its retry too, and didn't fail" })
    expect(failedTwice([failed(LANDED + DAY), failed(LANDED + DAY + DAY - 1)])).toBe(true)
    expect(
      failedTwice([failed(LANDED + 3 * DAY), { at: at(LANDED + 3 * DAY + 60_000), by: ci, body: 'Failed again.\n\nFailed, on' }]),
    ).toBe(true)
    // Two days apart is flaky, and so is a retry that passed.
    expect(failedTwice([failed(LANDED + DAY), failed(LANDED + 3 * DAY)])).toBe(false)
    expect(failedTwice([failed(LANDED + DAY), { at: at(LANDED + DAY + 60_000), by: ci, body: 'Failed, then passed on its retry' }])).toBe(
      false,
    )
    // Only CI's word counts, and only since owners and ends landed.
    expect(failedTwice([failed(LANDED + DAY), failed(LANDED + DAY + 60_000, 'someone')])).toBe(false)
    expect(failedTwice([failed(LANDED - DAY), failed(LANDED - DAY + 60_000)])).toBe(false)
  })
})

describe('a test’s owner', () => {
  test('is the last commit to its file or what it imports, with its pull request and session', () => {
    const root = mkdtempSync(join(tmpdir(), 'tend-'))
    const git = (...args: ReadonlyArray<string>) =>
      execFileSync('git', ['-c', 'user.name=Someone', '-c', 'user.email=someone@example.com', ...args], { cwd: root, encoding: 'utf8' })
    git('init', '--quiet')
    mkdirSync(join(root, 'src'))
    mkdirSync(join(root, 'tests'))
    writeFileSync(join(root, 'src/words.ts'), 'export const said = 1\n')
    writeFileSync(join(root, 'tests/words.test.ts'), 'expect(said).toBe(1)\n')
    git('add', '.')
    git('commit', '--quiet', '-m', 'Words the window says (#1200)')
    writeFileSync(join(root, 'src/words.ts'), 'export const said = 2\n')
    git('commit', '--quiet', '-am', 'Say it once (#1219)\n\nClaude-Session: https://claude.ai/code/session_1')
    writeFileSync(join(root, 'README.md'), '# Elsewhere\n')
    git('add', '.')
    git('commit', '--quiet', '-m', 'Docs (#1230)')
    const owner = ownerOf(['tests/words.test.ts', 'src/words.ts'], git)
    expect(owner).toMatchObject({
      subject: 'Say it once (#1219)',
      pull: 1219,
      session: 'https://claude.ai/code/session_1',
      file: 'src/words.ts',
    })
    expect(owner?.commit).toMatch(/^[0-9a-f]{40}$/)
    expect(ownerOf(['tests/words.test.ts'], git)).toMatchObject({ pull: 1200, session: undefined, file: 'tests/words.test.ts' })
    expect(ownerOf(['gone.ts'], git)).toBeUndefined()
    expect(described(owner!, 'someone')).toBe(
      `#1219 (Say it once) by someone, session https://claude.ai/code/session_1: the last to change \`src/words.ts\`, on ${owner?.date}`,
    )
    expect(described({ commit: 'f'.repeat(40), date: '2026-11-30', subject: 'Say it once' })).toBe(
      'ffffffff (Say it once): the last to change what it covers, on 2026-11-30',
    )
  })
})

/** A small repository: a runtime test of its words, through the tests' support. */
const FILES: Record<string, string> = {
  'packages/runtime/package.json': JSON.stringify({ name: '@althar/runtime' }),
  'packages/runtime/src/words.ts': 'export const said = 1',
  'packages/runtime/tests/support.ts': 'export const start = 1',
  'packages/runtime/tests/words.test.ts': "import { said } from '../src/words'\nimport { start } from './support'",
}
const REPO = { files: Object.keys(FILES), read: (path: string) => FILES[path] ?? '' }
const WORDS = { file: 'packages/runtime/tests/words.test.ts', name: 'says it once' }

/** When the night tends them: a few days after the quarantines open before ends landed lapsed. */
const NIGHT = GRACE_ENDS + 2 * DAY

/** Git with a whole history, whose last commit to what a test covers is #1219's. */
const git = (...args: ReadonlyArray<string>) => {
  if (args[0] === 'rev-parse') return 'false\n'
  if (args.includes('--name-only')) return '\npackages/runtime/src/words.ts\n'
  return `${'a'.repeat(40)}\x1f2026-11-30\x1fSay it once (#1219)\x1fhttps://claude.ai/code/session_1\n`
}

/** An open issue labelled flaky, as GitHub's API lists it. */
const open = (number: number, test: { file: string; name: string }, more: Record<string, unknown> = {}) => ({
  number,
  title: titleOf(test),
  opened: at(NIGHT - DAY),
  by: ci,
  labels: ['flaky'],
  body: 'Failed in CI.',
  ...more,
})

/** GitHub, with these open issues and their comments: what tend asked of it, and what it wrote. */
const github = (issues: ReadonlyArray<ReturnType<typeof open>>, comments: Record<number, ReadonlyArray<Said>> = {}, author?: string) => {
  const wrote: Array<ReadonlyArray<string>> = []
  const gh = (...args: ReadonlyArray<string>) => {
    const [, second = '', third = ''] = args
    if (third.includes('/issues?labels=flaky')) return issues.map((issue) => JSON.stringify(issue)).join('\n')
    if (third.includes('/comments?'))
      return (comments[Number(/issues\/(\d+)\//.exec(third)?.[1])] ?? []).map((one) => JSON.stringify(one)).join('\n')
    if (second.includes('/pulls/')) {
      if (author === undefined) throw new Error('gh: HTTP 404')
      return `${author}\n`
    }
    wrote.push(args)
    return ''
  }
  return { gh, wrote }
}

const failure = (when: number) => ({ at: at(when), by: ci, body: "Failed, on its retry too, and didn't fail" })
const LAPSED =
  "Its quarantine has lapsed: from now on the test is skipped on pull requests, in the merge queue and after merge, and listed on every job's summary there; it still runs every night, where it gates. Fix it, or delete it, and close this from that pull request."
const OWNER =
  '#1219 (Say it once) by @someone, session https://claude.ai/code/session_1: the last to change `packages/runtime/src/words.ts`, on 2026-11-30'

describe('the night’s tending', () => {
  test('names each quarantine’s owner on its issue, and labels broken each that lapsed, saying so to the owner', () => {
    const { gh, wrote } = github(
      [
        // Held: it gets its owner, and nothing more.
        open(1, WORDS),
        // A week old: lapsed. Its owner was named already.
        open(
          2,
          { ...WORDS, name: 'aged' },
          { opened: at(NIGHT - 8 * DAY), body: 'Failed in CI.\n\n**Owner:** #1200 (Words) by someone <!-- owner -->' },
        ),
        // Failed on its retry twice in a day: broken.
        open(3, { ...WORDS, name: 'twice' }),
        // Opened by anyone before ends landed, and lapsed when its grace did; of a test git doesn't know.
        open(4, { file: 'packages/runtime/tests/gone.test.ts', name: 'went' }, { opened: '2026-11-03T23:14:32Z', by: 'someone' }),
        // No test's quarantine.
        open(5, WORDS, { title: 'models.test: twice on Windows' }),
        // Labelled broken already: it gets its owner, and nothing more.
        open(6, { ...WORDS, name: 'broken' }, { labels: ['flaky', 'broken'], body: null }),
      ],
      { 1: [failure(NIGHT - DAY / 2)], 3: [failure(NIGHT - DAY / 2), failure(NIGHT - DAY / 4)] },
      'someone',
    )
    tend('AltharIDE/althar', gh, git, REPO, NIGHT)
    const owner = `${OWNER.replace('@someone', 'someone')} <!-- owner -->`
    expect(wrote).toEqual([
      [
        'label',
        'create',
        'broken',
        '--color',
        'B60205',
        '--description',
        'A flaky test whose quarantine lapsed: skipped in CI but at night',
        '--force',
      ],
      ['issue', 'edit', '1', '--body', `Failed in CI.\n\n**Owner:** ${owner}`],
      ['issue', 'edit', '2', '--add-label', 'broken'],
      [
        'issue',
        'comment',
        '2',
        '--body',
        `It has been quarantined since ${day(NIGHT - 8 * DAY)}, and a quarantine lasts a week. ${LAPSED}\n\nOwner: ${OWNER}.`,
      ],
      ['issue', 'edit', '3', '--body', `Failed in CI.\n\n**Owner:** ${owner}`],
      ['issue', 'edit', '3', '--add-label', 'broken'],
      ['issue', 'comment', '3', '--body', `It failed on its retry twice in a day: broken, not flaky. ${LAPSED}\n\nOwner: ${OWNER}.`],
      ['issue', 'edit', '4', '--add-label', 'broken'],
      [
        'issue',
        'comment',
        '4',
        '--body',
        `It has been quarantined since 2026-11-03, and a quarantine lasts a week (one open before quarantines had an end lasted until ${day(GRACE_ENDS)}). ${LAPSED}`,
      ],
      ['issue', 'edit', '6', '--body', `\n\n**Owner:** ${owner}`],
    ])
  })

  test('names the owner as its issue has it where GitHub can’t say who wrote the change', () => {
    const { gh, wrote } = github([
      open(2, WORDS, { opened: at(NIGHT - 8 * DAY), body: '**Owner:** #1200 (Words) by someone <!-- owner -->' }),
    ])
    tend('AltharIDE/althar', gh, git, REPO, NIGHT)
    expect(wrote.at(-1)?.at(-1)).toMatch(/\n\nOwner: #1200 \(Words\) by someone\.$/)
  })

  test('names a change that landed without a pull request by its commit, and no author where GitHub gives none', () => {
    // Pushed, not merged from a pull request: GitHub has no pull request to ask who wrote it.
    const pushed = (...args: ReadonlyArray<string>) =>
      args[0] === 'log' && !args.includes('--name-only') ? `${'b'.repeat(40)}\x1f2026-11-29\x1fSay it once\x1f\n` : git(...args)
    const first = github([open(1, WORDS)], {}, 'someone')
    tend('AltharIDE/althar', first.gh, pushed, REPO, NIGHT)
    expect(first.wrote.at(-1)).toEqual([
      'issue',
      'edit',
      '1',
      '--body',
      'Failed in CI.\n\n**Owner:** bbbbbbbb (Say it once): the last to change `packages/runtime/src/words.ts`, on 2026-11-29 <!-- owner -->',
    ])
    const blank = github([open(1, WORDS)], {}, '')
    tend('AltharIDE/althar', blank.gh, git, REPO, NIGHT)
    expect(blank.wrote.at(-1)?.at(-1)).toBe(`Failed in CI.\n\n**Owner:** ${OWNER.replace(' by @someone', '')} <!-- owner -->`)
  })

  test('tends nothing with a shallow history, where an owner would be a guess', () => {
    const { gh, wrote } = github([open(1, WORDS)])
    expect(() => tend('AltharIDE/althar', gh, () => 'true\n', REPO, NIGHT)).toThrow('git has a shallow history here')
    expect(wrote).toEqual([])
  })
})
