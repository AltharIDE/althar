import { mkdtempSync, readFileSync, realpathSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import {
  activeSelection,
  approve,
  checkUpdates,
  diffLines,
  type Files,
  findSkills,
  type GitHubAccess,
  listInstalls,
  parseFrontmatter,
  parseGitHubSource,
  projectRun,
  resolveTree,
  rollBack,
  setActive,
  stageFromGitHub,
  treeHash,
  uninstall,
  validateSkill,
} from '@althar/skills'
import { vectors } from '@althar/testing/vectors'
import { Cause, Effect, Exit } from 'effect'
import { afterAll, describe, it } from 'vitest'

import { treeOf } from '../../../../provider-adapters/tests/vectors/stagedTree'
import { clean, fakeGitHub, skillMd, tree } from '../../../../skills/tests/support'

/*
 * Skills as the TypeScript reads, checks, stores, fetches and lays them out, for the Rust to do the same (apps/runtime/
 * crates/skills/tests): what each `SKILL.md` says and is refused for, and a store taken through a person's steps over a
 * GitHub whose every answer is in the vector, with what each step gave, what was asked and what the store then held.
 */

const vectorsOf = (name: string) =>
  vectors(new URL(`../../../../../apps/runtime/crates/skills/tests/vectors/${name}.json`, import.meta.url))

const A = 'a'.repeat(40)
const B = 'b'.repeat(40)
const C = 'c'.repeat(40)
const front = (said: string) => skillMd(`name: my-skill\ndescription: d\n${said}`)

/** Front matters of every kind of YAML a person might write, right or wrong. */
const FRONTS: ReadonlyArray<string> = [
  'name: my-skill\ndescription: Use when testing.\nlicense: MIT\nmetadata:\n  author: someone',
  'name: "my-skill"\ndescription: \'It\'\'s "quoted" \\n\'',
  'name: my-skill\ndescription: "a\\tb\\u00e9\\x41\\\n  joined"',
  'name: my-skill\ndescription: |\n  Two\n  lines\n\n  ---\n  and a rule\n',
  'name: my-skill\ndescription: >-\n  Folded\n  into one\n\n  but two',
  'name: my-skill\ndescription: >+\n  kept\n\n\nlicense: x',
  'name: my-skill\ndescription: plain that\n  goes on\n  # not this\nlicense: a # nor this',
  'name: my-skill\ndescription: a: b',
  'name: my-skill\ndescription: [a, b]',
  'name: my-skill\ndescription: {a: 1, b: [x, {c: d}]}',
  'name: 12\ndescription: 0x1F\nlicense: 0o17\ncolor: 1e3',
  'name: true\ndescription: null\nlicense: ~\ncolor:',
  'name: yes\ndescription: no\nlicense: on\ncolor: False',
  'name: .inf\ndescription: -.INF\nlicense: .NaN\ncolor: -0\nshape: 1_000\nsize: +12.5e-3\nage: 0b101\nold: 017\nend: 1.',
  'name: 2001-12-14\ndescription: 2001-12-14t21:59:43.10-05:00\nlicense: 2001-1-1 2:3:4',
  'name: my-skill\ndescription: d\nmetadata: 2001-12-14',
  'name: my-skill\ndescription: d\nmetadata: {}',
  'name: my-skill\ndescription: d\nmetadata: []',
  'name: my-skill\ndescription: d\nmetadata: [a]',
  'name: my-skill\ndescription: d\nmetadata:\n  a: "1"\n  b: 2',
  'name: my-skill\ndescription: d\nmetadata:\n  a: "1"\n  b: 2001-01-01',
  'name: my-skill\nname: other\ndescription: d',
  'name: my-skill\n"name": other\ndescription: d',
  '1: a\n"1": b',
  'b: 1\n10: x\n2: y\na: 2\n-1: z\n01: w',
  'base: &b {x: 1, y: 2}\nmore:\n  <<: *b\n  y: 3',
  'base: &b {x: 1}\nother: &o {x: 2, z: 3}\nmore:\n  <<: [*b, *o]',
  'more:\n  <<: 3',
  'more:\n  "<<": 3',
  'a: &x text\nb: *x\nc: *gone',
  'a: &x text\nb: *x',
  'a: !!str 12\nb: !!int "12"\nc: !!float 1\nd: !!bool "true"\ne: !!null ~\nf: !!null',
  'a: !!null ""',
  'a: !!int 1.5',
  'a: !!bool x',
  'a: !!timestamp x',
  'a: !!binary "a b"',
  'a: !!binary aGk',
  'a: !mine 12',
  'a: !!set {x, y}\nb: !!omap [x: 1]',
  '? a\n: b\n? c',
  '? [a, b]\n: c',
  '? {a: b}\n: c',
  '- a\n- b',
  'just text',
  '',
  '# only this',
  '{a: b',
  '[a, b',
  'a: "open',
  'a: b\n c: d',
  'a:\n\tb: c',
  'a: b\n---\nc: d',
  '%YAML 1.2\n---\na: b',
  'a: @b',
  'a: `b',
  'a: %b',
  'a: "\\q"',
  'a: é𝒳\u2028b',
  'a: \u0007',
  'a: "\u0007"',
  'null: a\ntrue: b\n1.5: c',
  'toString: a\nconstructor: b\n__proto__: c',
  'a: - b',
  'a:\n- b\n- c\nd: e',
  `a: ${'['.repeat(99)}${']'.repeat(99)}`,
  `a: ${'['.repeat(120)}${']'.repeat(120)}`,
]

const TEXTS: ReadonlyArray<string> = [
  '---\nname: a\n---\nBody.',
  '\uFEFF---\r\nname: a\r\n---\r\nBody.\r\n',
  '--- \nname: a\n--- \nBody.',
  '---\nname: a\n--- \nBody.',
  '  ---\n  name: a\n  ---\nBody.',
  '---\nname: a\n---',
  '---\n---\nBody.',
  '---',
  '',
  'no block',
  '---\nname: a\nno end',
  '----\nname: a\n----\n',
]

const SKILLS: Readonly<Record<string, Readonly<Record<string, string>>>> = {
  nothing: {},
  'no skill': { 'README.md': 'x' },
  'no block': { 'SKILL.md': 'text' },
  'a mark first': { 'SKILL.md': `\uFEFF${front('')}` },
  'another name': { 'SKILL.md': skillMd('name: other\ndescription: d') },
  'a wrong name': { 'SKILL.md': skillMd('name: My_Skill\ndescription: d') },
  'a long name': { 'SKILL.md': skillMd(`name: ${'a'.repeat(65)}\ndescription: d`) },
  'a name that ends on a line': { 'SKILL.md': skillMd('name: "my-skill\\n"\ndescription: d') },
  'no description': { 'SKILL.md': skillMd('name: my-skill\ndescription: "  "') },
  'a description at the limit': { 'SKILL.md': skillMd(`name: my-skill\ndescription: ${'𝒳'.repeat(512)}`) },
  'a description over it': { 'SKILL.md': skillMd(`name: my-skill\ndescription: ${'𝒳'.repeat(512)}x`) },
  'a long compatibility': { 'SKILL.md': front(`compatibility: ${'x'.repeat(501)}`) },
  'a compatibility that isn’t text': { 'SKILL.md': front('compatibility: 1') },
  'a licence that isn’t text': { 'SKILL.md': front('license: 3') },
  'no licence, said': { 'SKILL.md': front('license:') },
  'what it may do': { 'SKILL.md': front('allowed-tools: Bash(git:*)\nhooks:\n  PreToolUse: []\ncolor: red') },
  'metadata that is bytes': { 'SKILL.md': front('metadata: !!binary aGk=') },
  'scripts and pushes': {
    'SKILL.md': `${front('')}Run \`git push -u origin x\` then \`gh  pr create\`.`,
    'scripts/run': 'git\npush',
    'tools/a.py': 'glab mr merge',
    'b.txt': 'git pushover, agit push, gh pr view',
    'c.bin': 'git push\0',
  },
  'unsafe paths': { 'SKILL.md': front(''), '../a.md': 'x', '/b': 'x', 'c\\d': 'x', 'C:/e': 'x', './f': 'x', 'g//h': 'x', 'i/': 'x' },
  'a file at the limit and one over it': { 'SKILL.md': front(''), 'a.md': 'x'.repeat(1024 * 1024), 'b.md': 'x'.repeat(1024 * 1024 + 1) },
  'names that are whole numbers': {
    'b.md': 'b',
    '10': 'ten',
    'a.md': 'a',
    '2': 'two',
    '02': 'none',
    'Z.md': 'z',
    '𝒳.md': 'x',
    'ﬀ.md': 'ff',
  },
}

/** A skill's files as a vector says them: one that is a letter over and over, by how many. */
const said = (files: Readonly<Record<string, string>>) =>
  Object.entries(files).map(([path, text]) => [path, text.length > 4096 ? { x: text.length } : text])

describe('a skill', () => {
  const held = vectorsOf('skills')
  afterAll(() => held.kept())

  it('says what its SKILL.md says', () => {
    for (const [at, text] of [...FRONTS.map((one) => skillMd(one, 'Body.\n')), ...TEXTS].entries()) {
      const read = parseFrontmatter(text)
      held.vector(`read ${at}`, text, read === null ? null : { data: JSON.parse(JSON.stringify(read.data)) as unknown, body: read.body })
    }
  })

  it('is checked, and named by its files', () => {
    for (const [name, files] of Object.entries(SKILLS)) {
      const all: Files = tree(files)
      held.vector(`check: ${name}`, said(files), { checked: validateSkill('my-skill', all, undefined, 'flag'), hash: treeHash(all) })
    }
  })

  it('is told apart from the version before it, line by line', () => {
    const long = Array.from({ length: 12 }, (_, at) => `line ${at}`)
    const cases: ReadonlyArray<readonly [string, string]> = [
      ['', ''],
      ['', 'a\n'],
      ['a\n', ''],
      ['a\nb\nc', 'a\nc'],
      ['a\nb\nc', 'c\nb\na'],
      ['x\na\nx\nb', 'a\nx\nb\nx'],
      [long.join('\n'), long.with(1, 'first').with(9, 'last').join('\n')],
      [long.join('\n'), [...long.slice(4), ...long.slice(0, 4)].join('\n')],
    ]
    for (const [at, [before, after]] of cases.entries()) held.vector(`diff ${at}`, { before, after }, diffLines(before, after))
  })

  it('is found from what a person pastes', () => {
    for (const text of [
      'https://github.com/obra/superpowers/tree/main/skills/brainstorming',
      'github.com/obra/superpowers.git',
      'obra/superpowers',
      'http://www.github.com/a/b/',
      'https://gitlab.com/a/b',
      ' github.com/obra/superpowers/tree/main/skills// ',
      'https://github.com/a/b/tree/',
      'https://github.com/a/b/tree/x.git',
      'https://github.com/a/b/blob/main/SKILL.md',
      'https://github.com/a/b?tab=readme',
      'HTTPS://GitHub.com/a/b',
      'a/b/c',
      'é/b',
      'a',
      '',
      '//a/b//',
    ])
      held.vector(`source ${text}`, text, parseGitHubSource(text))
  })
})

type Repos = Parameters<typeof fakeGitHub>[0]
type Answer = { readonly status: number; readonly body: string; readonly location?: string }
type Step = { readonly do: string; readonly [field: string]: unknown }

interface Told {
  readonly name: string
  /** What installs.json holds before the first step. */
  readonly installs?: string
  readonly repos: Repos
  /** What a host that lies, is down or sends on says for a path, in place of what the repositories hold. */
  readonly instead?: Readonly<Record<string, Answer>>
  readonly steps: ReadonlyArray<Step>
}

/** A GitHub over a case's repositories, every answer it gives kept. */
const heard = (repos: Repos, instead: Told['instead'] = {}) => {
  const answers: Record<string, Answer> = {}
  const asked: string[] = []
  const fake = () => fakeGitHub(repos).access
  const access: GitHubAccess = {
    api: 'https://api.test',
    raw: 'https://raw.test',
    fetch: async (input) => {
      const url = new URL(input)
      const path = `${url.host === 'api.test' ? '/api' : '/raw'}${url.pathname}${url.search}`
      asked.push(path)
      const other = instead[path]
      const response = other === undefined ? await fake().fetch?.(input) : new Response(other.body, { status: other.status })
      if (response === undefined) throw new Error('No fake')
      const body = await response.text()
      answers[path] = other ?? { status: response.status, body }
      return new Response(body, { status: response.status })
    },
  }
  return { access, answers, asked }
}

const source = (subpath: string, ref = 'main', repo = 'o/r') => ({ repo, subpath, ref })
const skill = (name: string, body = 'Do it.\n', licence = '\nlicense: MIT') =>
  skillMd(`name: ${name}\ndescription: Use when testing ${name}.${licence}`, body)

/** A repository that moves on: `next` is where its branch goes with the step that says so. */
const moving = {
  'o/r': {
    refs: { main: A, 'feature/new': B },
    commits: {
      [A]: {
        'skills/alpha/SKILL.md': skill('alpha'),
        'skills/alpha/references/more é#?.md': 'More.\n',
        'skills/beta/SKILL.md': skill('beta', 'Beta.\n', ''),
        'skills/beta/scripts/run': 'echo hi\n',
        'hooks/session-start.sh': 'echo hi\n',
      },
      [B]: { 'skills/alpha/SKILL.md': skill('alpha', 'Do it well.\n'), 'skills/beta/SKILL.md': skill('beta', 'Beta.\n', '') },
      [C]: { 'skills/alpha/SKILL.md': skill('alpha', 'Do it well.\n'), 'README.md': 'x' },
    },
    license: 'Apache-2.0',
  },
  'p/q': { refs: { HEAD: A }, commits: { [A]: { 'alpha/SKILL.md': skill('alpha', 'Theirs.\n') } } },
  'solo/one': { refs: { v1: A }, commits: { [A]: { 'SKILL.md': skill('one', 'Alone.\n', '') } }, license: 'NOASSERTION' },
  'bad/tree': {
    refs: { main: A },
    commits: {
      [A]: {
        'link/SKILL.md': skill('link'),
        'link/to': { mode: '120000', type: 'blob' },
        'module/SKILL.md': skill('module'),
        'module/in': { mode: '160000', type: 'commit' },
        'refused/SKILL.md': skillMd('name: refused\ndescription: d\nhooks: {}'),
        'back\\slash/SKILL.md': skill('x'),
        'odd/SKILL.md': skill('odd'),
        'odd/a\\b.md': 'x',
        'big/SKILL.md': skill('big'),
        'big/a.md': 'x'.repeat(1024 * 1024 + 1),
        'deep/er/SKILL.md': skill('er'),
      },
    },
  },
  'too/many': {
    refs: { main: A },
    commits: { [A]: Object.fromEntries(['SKILL', ...Array.from({ length: 200 }, (_, at) => at)].map((name) => [`many/${name}.md`, 'x'])) },
  },
} satisfies Repos

const CASES: ReadonlyArray<Told> = [
  {
    name: 'a skill reviewed, installed, updated and taken back',
    repos: moving,
    steps: [
      { do: 'find', repo: 'o/r', sha: A },
      { do: 'tree', repo: 'o/r', tree: 'main/skills/alpha' },
      { do: 'tree', repo: 'o/r', tree: 'feature/new/skills/alpha' },
      { do: 'tree', repo: 'o/r', tree: 'feature/new' },
      { do: 'tree', repo: 'o/r', tree: 'main/' },
      { do: 'tree', repo: 'o/r', tree: 'gone/skills' },
      { do: 'tree', repo: 'o/r', tree: 'main../x' },
      { do: 'stage', ...source('/skills/alpha//') },
      { do: 'approve', id: 'alpha', ...source('skills/alpha'), sha: A },
      { do: 'updates' },
      { do: 'move', repo: 'o/r', ref: 'main', sha: B },
      { do: 'stage', ...source('skills/beta') },
      { do: 'approve', id: 'beta', ...source('skills/beta'), sha: B },
      { do: 'updates' },
      { do: 'approve', id: 'alpha', ...source('skills/alpha'), sha: B },
      { do: 'active', id: 'alpha', active: false },
      { do: 'move', repo: 'o/r', ref: 'main', sha: C },
      { do: 'updates' },
      { do: 'stage', ...source('alpha', 'HEAD', 'p/q') },
      { do: 'approve', id: 'alpha', ...source('alpha', 'HEAD', 'p/q'), sha: A },
      { do: 'approve', id: 'alpha', ...source('alpha', 'HEAD', 'p/q'), sha: A, replace: true },
      { do: 'back', id: 'alpha' },
      { do: 'back', id: 'alpha' },
      { do: 'back', id: 'alpha' },
      { do: 'back', id: 'gone' },
      { do: 'active', id: 'gone', active: true },
      { do: 'active', id: 'alpha', active: true },
      { do: 'project', run: 'r1', agent: 'claude-code', layout: 'claude-plugin' },
      { do: 'project', run: 'r1', agent: 'codex', layout: 'agents' },
      { do: 'project', run: 'r1', agent: 'pi' },
      { do: 'project', run: 'r1', agent: 'pi' },
      { do: 'project', run: '..', agent: 'pi' },
      { do: 'uninstall', id: 'beta' },
      { do: 'uninstall', id: 'beta' },
      { do: 'project', run: 'r2', agent: 'pi' },
      { do: 'listed' },
    ],
  },
  {
    name: 'what GitHub or a repository keeps from being installed',
    repos: moving,
    instead: {
      '/api/repos/lies/a/commits/main': { status: 200, body: `${A}\n` },
      [`/api/repos/lies/a/git/trees/${A}?recursive=1`]: {
        status: 200,
        body: JSON.stringify({ tree: [{ path: 'SKILL.md', mode: '100644', type: 'blob', sha: B, size: 3 }], truncated: false }),
      },
      [`/raw/lies/a/${A}/SKILL.md`]: { status: 200, body: 'lie' },
      '/api/repos/busy/a/commits/main': { status: 403, body: '{}' },
      '/api/repos/busy/b/commits/main': { status: 429, body: '{}' },
      '/api/repos/down/a/commits/main': { status: 502, body: '' },
      '/api/repos/odd/a/commits/main': { status: 200, body: 'main' },
      '/api/repos/large/a/commits/main': { status: 200, body: A },
      [`/api/repos/large/a/git/trees/${A}?recursive=1`]: { status: 200, body: JSON.stringify({ tree: [], truncated: true }) },
    },
    steps: [
      ...['link', 'module', 'refused', 'back\\slash', 'odd', 'big', 'deep', 'deep/er', 'a/../b', 'gone'].map((path) => ({
        do: 'stage',
        ...source(path, 'main', 'bad/tree'),
      })),
      { do: 'stage', ...source('many', 'main', 'too/many') },
      { do: 'approve', id: 'refused', ...source('refused', 'main', 'bad/tree'), sha: A },
      { do: 'approve', id: 'never', ...source('never'), sha: A, treeHash: 'd'.repeat(64) },
      { do: 'approve', id: 'never', ...source('never'), sha: A, treeHash: 'no hash' },
      { do: 'stage', ...source('', 'v1', 'solo/one') },
      ...['lies/a', 'busy/a', 'busy/b', 'down/a', 'odd/a', 'large/a', 'gone/a', 'no repository'].map((repo) => ({
        do: 'stage',
        ...source('', 'main', repo),
      })),
      { do: 'stage', ...source('skills/alpha', '') },
    ],
  },
  {
    name: 'a store with what an older Althar and a hand left in it',
    repos: moving,
    installs: `${JSON.stringify({
      version: 1,
      catalog: 'x',
      installs: [
        { id: 'shipped', source: 'althar-default', treeHash: 'e'.repeat(64), review: 'reviewed', active: true },
        {
          id: 'mine',
          source: 'local',
          treeHash: 'e'.repeat(64),
          review: 'not-reviewed',
          active: false,
          history: [{ treeHash: 'f'.repeat(64), source: 'althar-default' }],
        },
        { id: 'broken', source: 'github' },
        { source: 'nowhere' },
        3,
      ],
    })}`,
    steps: [
      { do: 'listed' },
      { do: 'project', run: 'r1', agent: 'pi' },
      { do: 'active', id: 'mine', active: true },
      { do: 'write', installs: '{nope' },
      { do: 'listed' },
      { do: 'write', installs: '{"version":2,"installs":[]}' },
      { do: 'listed' },
      {
        do: 'write',
        installs: JSON.stringify({
          version: 1,
          installs: [{ id: 'mine', source: 'local', treeHash: 'e'.repeat(64), review: 'not-reviewed', active: false }],
        }),
      },
      { do: 'active', id: 'mine', active: true },
      { do: 'active', id: 'mine', active: false },
      { do: 'project', run: 'r1', agent: 'pi' },
      { do: 'uninstall', id: 'mine' },
    ],
  },
]

/** What went wrong, as a vector keeps it: what a person is told whole, and of Althar's own side only that it was. */
const failed = (cause: Cause.Cause<unknown>) => {
  const error = Cause.squash(cause) as { readonly _tag?: string; readonly message?: string }
  return error._tag === 'SkillRefused' ? { refused: error.message } : { failed: true }
}

// A folder's modes are a Mac's and Linux's.
describe.skipIf(process.platform === 'win32')('a person’s skills', () => {
  const held = vectorsOf('store')
  afterAll(() => held.kept())

  for (const told of CASES)
    it(told.name, async () => {
      const at = realpathSync(mkdtempSync(join(tmpdir(), 'althar-skill-vectors-')))
      const root = join(at, 'skills')
      const repos: Repos = structuredClone(told.repos)
      const hashes = new Map<string, string>()
      const steps: unknown[] = []
      const does = (step: Step, access: GitHubAccess): Effect.Effect<unknown, unknown> => {
        const text = (name: string) => step[name] as string
        const where = { repo: text('repo'), subpath: text('subpath'), ref: text('ref') }
        switch (step.do) {
          case 'find':
            return findSkills(access, text('repo'), text('sha'))
          case 'tree':
            return resolveTree(access, text('repo'), text('tree'))
          case 'stage':
            return Effect.tap(stageFromGitHub(root, access, where), (card) =>
              Effect.sync(() => hashes.set(`${card.source.repo} ${card.source.subpath} ${card.source.sha}`, card.treeHash)),
            )
          case 'approve': {
            const reviewed = hashes.get(`${where.repo} ${where.subpath} ${text('sha')}`)
            return approve(root, {
              ...where,
              id: text('id'),
              sha: text('sha'),
              treeHash: step['treeHash'] === undefined ? (reviewed ?? '') : text('treeHash'),
              ...(step['replace'] === true ? { replace: true } : {}),
            })
          }
          case 'updates':
            return Effect.tap(checkUpdates(root, access), (checks) =>
              Effect.sync(() => {
                for (const check of checks)
                  if (check.state === 'available')
                    hashes.set(`${check.card.source.repo} ${check.card.source.subpath} ${check.card.source.sha}`, check.card.treeHash)
              }),
            )
          case 'back':
            return rollBack(root, text('id'))
          case 'active':
            return setActive(root, text('id'), step['active'] === true)
          case 'uninstall':
            return Effect.map(uninstall(root, text('id')), (was) => was ?? null)
          case 'listed':
            return Effect.map(listInstalls(root), (all) =>
              // Why one doesn't read is each side's own to word.
              all.map((one) => (one.ok ? one.install : { broken: one.id })),
            )
          case 'project':
            return Effect.gen(function* () {
              const selected = yield* activeSelection(root)
              const layout = step['layout'] as 'claude-plugin' | 'agents' | undefined
              const laid = yield* projectRun({
                root,
                runId: text('run'),
                agent: text('agent'),
                selected,
                capabilities: [],
                keepOutOf: ['/repo'],
                ...(layout === undefined ? {} : { layout }),
              })
              return { ...laid, directory: laid.directory.replace(at, '$AT'), tree: treeOf(join(root, 'runs')) }
            })
          case 'move':
            return Effect.sync(() => {
              const refs = repos[text('repo')]?.refs ?? {}
              refs[text('ref')] = text('sha')
              return null
            })
          case 'write':
            return Effect.sync(() => (writeFileSync(join(root, 'installs.json'), text('installs')), null))
          default:
            throw new Error(`no step ${step.do}`)
        }
      }
      try {
        if (told.installs !== undefined) {
          await Effect.runPromise(Effect.ignore(stageFromGitHub(root, heard(repos).access, source('skills/alpha'))))
          writeFileSync(join(root, 'installs.json'), told.installs)
        }
        const sent = []
        for (const step of told.steps) {
          const { access, answers, asked } = heard(repos, told.instead)
          const exit = await Effect.runPromiseExit(does(step, access))
          const gave: unknown = Exit.isSuccess(exit) ? exit.value : failed(exit.cause)
          const kept = (() => {
            try {
              return readFileSync(join(root, 'installs.json'), 'utf8')
            } catch {
              return null
            }
          })()
          sent.push({ ...step, ...(asked.length === 0 ? {} : { answers }) })
          steps.push({ gave: JSON.parse(JSON.stringify(gave)) as unknown, asked, installs: kept })
        }
        held.vector(told.name, { ...(told.installs === undefined ? {} : { installs: told.installs }), steps: sent }, steps)
      } finally {
        await clean(at)
      }
    })
})
