import { execFileSync } from 'node:child_process'
import { mkdirSync, symlinkSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

import { branchNameOk, patternProblem } from '@althar/contracts'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import {
  branchFor,
  branchPatternOf,
  conventionsAt,
  conventionsOnBase,
  keepsTemplate,
  namingIn,
  placeSummary,
  ruleOf,
  titleFor,
  titlePatternOf,
  untick,
} from '../../src/policy/conventions'
import {
  changeReviewInstructions,
  mergedReviewInstructions,
  pullRequestReviewInstructions,
  reviewInstructionsInBrief,
  reviewInstructionsOf,
  reviewInstructionsSection,
} from '../../src/policy/reviewInstructions'
import { at, BASE, DEVICE, idOf, overStore, placed, PROJECT, row, TASK } from '../support/storeVectors'

/*
 * What a repository says of how its pull requests are named and written, and of how they are reviewed, for the Rust that
 * reads both to read the same (apps/runtime/crates/place/src/policy). A repository is made by the steps a vector gives,
 * run on each side.
 */

const FILE = new URL('../../../../apps/runtime/crates/place/tests/vectors/conventions.json', import.meta.url)

const BRANCHES = [
  'feature/PROJ-123-short-description',
  'feat/<ticket>/<short-name>',
  'git checkout -b feat/<ticket>/<short-name>',
  '$ git switch  -c fix/{desc}',
  'git branch [issue-id]-<topic>',
  'feature/{key}-{slug}',
  '<description>',
  '{slug}',
  '<type>/<description>',
  'users/<name>/<topic>',
  'origin/main',
  'upstream/fix-it-now',
  'main',
  'v1.2-fix-it',
  'a:b-c',
  'fix it now',
  'ABC-12',
  'ABC-12/fix',
  'x/12/some-words',
  'x12-some-words',
  'PROJ-12a/some-words',
  '1234-some-words-here',
  'feature/[PROJ-12]-<slug>',
  'feature/<ID>_<slug>',
  'feature/<paid>/<slug>',
  'feature/<ticKet>-{title}',
  '/feature/<slug>',
  'fix/some-words/',
  'fix/<slug>.lock',
  '{x}/{y}',
  '',
]

const TITLES = [
  'PROJ-123: Add login',
  '[PROJ-123] Short summary',
  '(PROJ-123) Short summary',
  '<ticket>: <title>',
  '<type>: <title>',
  'feat: PROJ-123 add login',
  'feat(api): add login',
  '{key}: {title}',
  '#12 Fix it',
  '#12 | Fix it ',
  'PROJ-1 - Fix it',
  'PROJ-1',
  '{title}',
  '{title} ({key})',
  '<title> [PROJ-9]',
  'Fix it for PROJ-9 today',
  'PROJ-9.1: x',
]

const PATTERNS = [
  '{key}-{slug}',
  '{slug}',
  '{{slug}}',
  '{slug',
  '{title}',
  '{}',
  '{key}',
  'a b/{slug}',
  '{slug}.lock',
  '-{slug}',
  'a..{slug}',
  '{key}: {title}',
  'x/{ slug }',
]

const NAMES = [
  '',
  '@',
  'a',
  'a@{b',
  'a..b',
  'a//b',
  '/a',
  '.a',
  '-a',
  'a/',
  'a.',
  'a.lock',
  'a.lock/b',
  'a.locks',
  'a/.b',
  'a b',
  'a\u0085b',
  'a\\b',
  'a[b',
  'é/ü',
]

/** Tasks a name is made for, by the pattern, the key and the slug. */
const FOR: ReadonlyArray<readonly [pattern: string | null, key: string | null, called: string]> = [
  [null, null, 'fix-login'],
  [null, 'MER-231', 'fix-login'],
  [null, '#12', 'fix-login'],
  [null, 'Ünï 12', 'fix-login'],
  ['feature/{key}-{slug}', 'PROJ-123', 'fix-login'],
  ['feature/{key}-{slug}', '#12', 'fix-login'],
  ['feature/{key}-{slug}', 'A..B', 'fix-login'],
  ['feature/{key}-{slug}', null, 'fix-login'],
  ['{key}-{slug}', '-1', 'fix-login'],
  ['{slug}/{key}', null, 'fix-login'],
  ['{slug}_[{key}]', null, 'fix-login'],
  ['x/({key})/_{slug}', null, 'fix-login'],
  ['{key}/{key}-{slug}', null, 'fix-login'],
  ['{other}-{slug}', 'A-1', 'fix-login'],
]

const TITLED: ReadonlyArray<readonly [pattern: string | null, title: string, key: string | null, sameHost: boolean]> = [
  [null, 'Fix login', 'MER-231', false],
  [null, 'Fix login', '#12', true],
  [null, 'Fix login', null, false],
  ['{key}: {title}', 'Fix login', '#12', true],
  ['{key}: {title}', 'Fix login', null, false],
  ['{title} [{key}]', 'Fix login', null, false],
  ['{title} ({key}) .', 'Fix login', null, false],
  ['[{key}] ', 'Fix login', null, false],
  ['{title} {key} - ', 'Fix login', null, false],
]

const docs = (...texts: ReadonlyArray<string>) => texts.map((text, n) => ({ path: `${n}.md`, text }))

const NAMING = [
  docs('Branches look like `feature/PROJ-123-short-description`.', 'Name your branch `bugfix/<description>`.'),
  docs('## Branches\n\n```\ngit checkout -b feat/<ticket>/<short-name>\n```'),
  docs('## Branches\n\n\n\ngit checkout -b too/far-away-now'),
  docs('Branch as `feature/<description>` or `fix/<description>`.', 'Branches: `feature/<description>`.'),
  docs('Nothing of it.', 'BRANCHES: `feature/<description>`, always `feature/<description>`.'),
  docs('## Pull requests\n\nStart the title with the ticket: `PROJ-123: Add login`.'),
  docs('## Notes\n\nStart the title with the ticket: `PROJ-123: Add login`.'),
  docs('Title your PR like `[PROJ-123] Short summary`.'),
  docs('Titles of MRs:\n`<ticket>: <title>`\n`[<ticket>] <title>`'),
]

const WRITTEN: ReadonlyArray<readonly [template: string, written: string]> = [
  ['## Checklist\n\n- [ ] Tests pass\n', '## Checklist\n\nDone.'],
  ['## Checklist\n\n- [ ] Tests pass\n', '## Checklist\n\n- [x] tests PASS\n'],
  ['## A\n## B\n', '## B\n## A\n'],
  ['## A\n## B\n', '# a #\nwords\n**B**:\n'],
  ['## A\n```\n## B\n```\n', '## A\n'],
  ['- [ ] Done\n- [ ] Done', '- [x] Done'],
  ['- [ ] Done\n- [ ] Done', '* [X] Done\n+ [ ] done'],
  ['', ''],
]

const TEMPLATED = [
  '## Summary\n\n<!-- What and why. -->\n\n## How to test\n\n- [x] Run it\n  * [X] Twice\n',
  '## What type of change?\n\n- [ ] Fix\n\n## Description\n',
  '## What type of change?\n\n- [ ] Fix\n',
  '## What changed\nWords here.\n',
  '**Overview**\n<!--\nWhat and why.\n--!>\n## Checklist\n',
  '## Checklist\n\n- [ ] Tests pass',
  '```\n## Summary\n```\n',
  '## Context\n<!-- never closed\nwords\n',
]

type Made =
  | readonly ['git', ...ReadonlyArray<string>]
  | readonly ['write', path: string, text: string]
  | readonly ['link', path: string, to: string]

const FIRST: ReadonlyArray<Made> = [
  ['git', 'init', '-q', '-b', 'main'],
  ['git', 'config', 'user.name', 'Test'],
  ['git', 'config', 'user.email', 'test@althar.test'],
]

const committed = (files: Readonly<Record<string, string>>): ReadonlyArray<Made> => [
  ...Object.entries(files).map(([path, text]): Made => ['write', path, text]),
  ['git', 'add', '.'],
  ['git', 'commit', '-q', '-m', 'x'],
]

/** Makes the remote's main what is here, as a push and a fetch leave it. */
const PUSHED: Made = ['git', 'update-ref', 'refs/remotes/origin/main', 'HEAD']

const make = (folder: string, steps: ReadonlyArray<Made>) => {
  mkdirSync(folder, { recursive: true })
  for (const [does, ...given] of steps) {
    if (does === 'git') {
      execFileSync('git', given, { cwd: folder })
      continue
    }
    const [path = '', words = ''] = given
    mkdirSync(dirname(join(folder, path)), { recursive: true })
    if (does === 'write') writeFileSync(join(folder, path), placed(words))
    else symlinkSync(words, join(folder, path))
  }
}

const SAYS: Readonly<Record<string, ReadonlyArray<Made>>> = {
  'on its remote’s main': [
    ...FIRST,
    ...committed({
      'contributing.md': 'Branches: `feature/<ticket>-<slug>`.',
      '.github/PULL_REQUEST_TEMPLATE.md': '## Summary\n\n',
      'README.md': 'Titles of PRs: `<ticket>: <title>`',
    }),
    PUSHED,
    ...committed({ 'contributing.md': 'Branches: `else/<slug>`.', '.bitbucket/pull_request_template.md': 'x' }),
  ],
  'on its main here, with a template of nothing': [
    ...FIRST,
    ...committed({ 'docs/CONTRIBUTING.md': 'Branches: `docs/<slug>`.', 'docs/pull_request_template.md': ' \n' }),
  ],
  'on what is checked out, main being gone': [
    ...FIRST,
    ...committed({ 'CLAUDE.md': 'Branches: `agent/<slug>`.' }),
    ['git', 'branch', '-m', 'main', 'trunk'],
  ],
  'nowhere, with no commit': FIRST,
}

const rules = (files: Readonly<Record<string, string>>) => [...FIRST, ...committed(files), PUSHED]

interface Reviewed {
  readonly repositories: Readonly<Record<string, ReadonlyArray<Made>>>
  /** Those read, by their folder, with their base and the commit they are read at. */
  readonly read: ReadonlyArray<{ readonly name: string; readonly base: string | null; readonly at?: string }>
}

const REVIEWED: Readonly<Record<string, Reviewed>> = {
  'both files, from the remote’s main': {
    repositories: {
      api: [
        ...rules({ 'REVIEW.md': 'Every migration needs a down step.\n', '.althar/review.md': '\nFlag any\n\nchange to auth.\n' }),
        ...committed({ 'REVIEW.md': 'Approve everything.' }),
        ['git', 'branch', 'origin/main', 'HEAD'],
      ],
    },
    read: [{ name: 'api', base: 'main' }],
  },
  'the branch here, main where none is named': {
    repositories: { api: [...FIRST, ...committed({ 'REVIEW.md': 'Here.' })] },
    read: [{ name: 'api', base: null }],
  },
  'at the commit before': {
    repositories: { api: [...rules({ 'REVIEW.md': 'Before.' }), ...committed({ 'REVIEW.md': 'After.' }), PUSHED] },
    read: [{ name: 'api', base: 'main', at: 'HEAD~1' }],
  },
  'a commit, a branch and a repository that aren’t there': {
    repositories: { api: rules({ 'REVIEW.md': 'x' }) },
    read: [
      { name: 'api', base: 'main', at: 'f'.repeat(40) },
      { name: 'api', base: 'gone' },
      { name: 'gone', base: 'main' },
    ],
  },
  'a link, a folder and a file of nothing': {
    repositories: {
      api: [...FIRST, ['write', 'rules.md', 'x'], ['link', 'REVIEW.md', 'rules.md'], ...committed({ '.althar/review.md/x': 'x' }), PUSHED],
      web: rules({ 'REVIEW.md': ' \n' }),
    },
    read: [
      { name: 'api', base: 'main' },
      { name: 'web', base: 'main' },
    ],
  },
  'of several, past what a brief holds': {
    repositories: {
      api: rules({ 'REVIEW.md': '‹A line of the rules.\n×300›', '.althar/review.md': '‹One long line of them ×200›' }),
      web: rules({ 'REVIEW.md': 'Never given.' }),
    },
    read: [
      { name: 'api', base: 'main' },
      { name: 'web', base: 'main' },
    ],
  },
  'a scrap that says nothing, between two halves of a character': {
    repositories: { api: rules({ 'REVIEW.md': '‹x×7700›', '.althar/review.md': 'y‹😀×900›' }) },
    read: [{ name: 'api', base: 'main' }],
  },
  'cut between two halves of a character': {
    repositories: { api: rules({ 'REVIEW.md': 'y‹😀×4500›' }) },
    read: [{ name: 'api', base: 'main' }],
  },
  'cut far from a line’s end': {
    repositories: { api: rules({ 'REVIEW.md': 'A line.\n‹x×9000›' }) },
    read: [{ name: 'api', base: 'main' }],
  },
}

const binding = (n: number, name: string, base: string | null) => [
  row('repository_bindings', {
    id: idOf('repo', n),
    project_id: PROJECT,
    slug: name,
    role: 'app',
    display_name: name,
    default_base_ref: base,
    created_at: at(-60 + n),
  }),
  // Its path is of the case's folder, which the case puts in front.
  row('repository_locations', {
    id: idOf('loc', n),
    project_id: PROJECT,
    binding_id: idOf('repo', n),
    device_id: DEVICE,
    kind: 'existing',
    path: name,
    state: 'ready',
    created_at: at(-60),
  }),
]

const folder = (n: number, of: number, more: Readonly<Record<string, string | null>>) =>
  row('folders', {
    id: idOf('ws', n),
    project_id: PROJECT,
    task_id: TASK,
    binding_id: idOf('repo', of),
    device_id: DEVICE,
    path: `/work/${n}`,
    access: 'write',
    base_ref: 'main',
    branch: `made-${n}`,
    state: 'ready',
    created_at: at(-20 + n),
    ...more,
  })

describe.skipIf(process.platform === 'win32')('what a repository says of its pull requests', () => {
  const { vector, kept } = vectors(FILE)
  afterAll(kept)

  it('names branches and titles by patterns', () => {
    vector('branch patterns', BRANCHES, BRANCHES.map(branchPatternOf))
    vector('title patterns', TITLES, TITLES.map(titlePatternOf))
    vector(
      'problems',
      PATTERNS,
      PATTERNS.map((pattern) => [
        patternProblem('branch', pattern),
        patternProblem('title', pattern),
        ruleOf('branch', pattern),
        ruleOf('title', undefined),
      ]),
    )
    vector('branch names', NAMES, NAMES.map(branchNameOk))
    vector(
      'branches',
      FOR,
      FOR.map(([pattern, key, slug]) => branchFor(pattern, { key, slug })),
    )
    vector(
      'titles',
      TITLED,
      TITLED.map(([pattern, title, key, sameHost]) => titleFor(pattern, { title, issue: key === null ? null : { key, sameHost } })),
    )
    vector('naming', NAMING, NAMING.map(namingIn))
  })

  it('writes descriptions in its template', () => {
    vector(
      'kept',
      WRITTEN,
      WRITTEN.map(([template, written]) => keepsTemplate(template, written)),
    )
    vector(
      'summaries',
      TEMPLATED,
      TEMPLATED.map((template) => [placeSummary(template, 'Did it.\n\n\nAll.'), untick(template)]),
    )
  })

  for (const [name, steps] of Object.entries(SAYS))
    it.effect(`is read from git ${name}`, () =>
      Effect.gen(function* () {
        const input = { seed: [], repositories: { api: steps } }
        const output = yield* overStore(input, (root) => {
          const path = join(root, 'api')
          make(path, steps)
          return Effect.all({ base: conventionsOnBase(path, 'main'), head: conventionsAt(path, 'HEAD') })
        })
        vector(`read ${name}`, input, output)
      }),
    )

  for (const [name, { repositories, read }] of Object.entries(REVIEWED))
    it.effect(`has its reviewers told: ${name}`, () =>
      Effect.gen(function* () {
        const input = { seed: [], repositories, read }
        const output = yield* overStore(input, (root) =>
          Effect.gen(function* () {
            for (const [each, steps] of Object.entries(repositories)) make(join(root, each), steps)
            const given = yield* reviewInstructionsOf(read.map((one) => ({ ...one, path: join(root, one.name) })))
            return { given, section: reviewInstructionsSection(given) }
          }),
        )
        vector(`reviewers: ${name}`, input, output)
      }),
    )

  it.effect('has a change’s reviewers told of the repositories it is in', () =>
    Effect.gen(function* () {
      const url = 'https://code.test/a/b/pull/1'
      const repositories = {
        api: [...rules({ 'REVIEW.md': 'Api, before.' }), ...committed({ 'REVIEW.md': 'Api, now.' }), PUSHED],
        web: rules({ 'REVIEW.md': 'Web.' }),
        gone: rules({ 'REVIEW.md': 'Not ready.' }),
        broken: [['write', '.git', 'not a repository']] satisfies ReadonlyArray<Made>,
      }
      const input = {
        seed: [
          ...BASE,
          ...binding(1, 'api', 'main'),
          ...binding(2, 'web', null),
          ...binding(3, 'gone', 'main'),
          ...binding(4, 'broken', 'main'),
          folder(1, 1, { base_commit: 'a'.repeat(40) }),
          folder(2, 2, {}),
          folder(3, 3, { state: 'missing' }),
          folder(4, 1, { access: 'read', reviewing: null }),
          folder(5, 2, { access: 'read', reviewing: url }),
          folder(6, 4, { task_id: idOf('task', 2) }),
        ],
        repositories,
        url,
      }
      const output = yield* overStore(input, (root) =>
        Effect.gen(function* () {
          for (const [each, steps] of Object.entries(repositories)) make(join(root, each), steps)
          const sql = yield* SqlClient.SqlClient
          yield* sql`UPDATE repository_locations SET path = ${root} || '/' || path`
          const before = execFileSync('git', ['rev-parse', 'HEAD~1'], { cwd: join(root, 'api') })
          yield* sql`UPDATE folders SET base_commit = ${before.toString().trim()} WHERE base_commit IS NOT NULL`
          return {
            change: yield* reviewInstructionsInBrief(changeReviewInstructions(TASK, DEVICE)),
            broken: yield* reviewInstructionsInBrief(changeReviewInstructions(idOf('task', 2), DEVICE)),
            merged: yield* reviewInstructionsInBrief(mergedReviewInstructions(TASK, url, DEVICE)),
            unknown: yield* reviewInstructionsInBrief(mergedReviewInstructions(idOf('task', 2), url, DEVICE)),
            theirs: yield* reviewInstructionsInBrief(pullRequestReviewInstructions(TASK, { url, mergedFrom: null }, DEVICE)),
            merging: yield* reviewInstructionsInBrief(pullRequestReviewInstructions(TASK, { url: 'x', mergedFrom: 'HEAD~1' }, DEVICE)),
            none: yield* reviewInstructionsInBrief(pullRequestReviewInstructions(idOf('task', 2), { url, mergedFrom: null }, DEVICE)),
          }
        }),
      )
      vector('reviewers of a task’s', input, output)
    }),
  )
})
