import { budget } from '@althar/testing/budget'
import { vectors } from '@althar/testing/vectors'
import { assert, describe, it } from '@effect/vitest'
import { afterAll, vi } from 'vitest'

import { answered, type Case, FUNCTIONS, runCase, type Said } from './gitStage'
import { seeded } from './hostile'

/*
 * What kit/git makes of what git answers, however it answers: each function that runs git, with git failing in every way it
 * can (its code, a signal, its time up, too long an answer, none started), and with answers no git would give, pieces of
 * what it reads in the wrong order among characters that break readers. Handed over without a process, and kept for the
 * Rust to make the same of (apps/runtime/crates/git/tests/git/vectors).
 */

vi.mock('../../../../src/kit/machine/spawner', async (original) => ({
  ...(await original<typeof import('../../../../src/kit/machine/spawner')>()),
  startApart: (command: Parameters<typeof answered>[0]) => answered(command),
}))

const { below, pick, text, bent } = seeded(20_261_228)

const [A, B, C] = ['a', 'b', 'c'].map((letter) => letter.repeat(40)) as [string, string, string]
const LONG = 'e'.repeat(64)
const IDS = [A, B, C, LONG, A.slice(1), `${A}a`, `${LONG}e`, A.toUpperCase(), '0'.repeat(40)]
const REPO = '<root>/repo'
const TARGET = { url: 'https://github.test/me/api.git', header: null }

/** How git can fail: said, not said, ended, stopped, and never started. */
const FAILURES: Readonly<Record<string, Said>> = {
  'fails with 1': { code: 1, out: `${A}\n`, err: '' },
  'fails with 128': {
    code: 128,
    err: "remote: no\nfatal: could not read Username for 'https://me:s3cret@github.test': terminal prompts disabled\n",
  },
  'is ended by a signal': { signal: 'KILL', out: 'part', err: ' part \n' },
  'says too much': { over: true, out: 'x'.repeat(50), err: 'and so' },
  'never answers': { hangs: true },
  'can’t start': { unstarted: { message: 'spawn git EACCES', code: 'EACCES' } },
  'isn’t there': { unstarted: { message: 'spawn git ENOENT', code: 'ENOENT' } },
  'can’t start, without a code': { unstarted: { message: 'The command runner stopped.', code: null } },
}

const REF_LINES = [
  ...IDS,
  '\t',
  '\n',
  'refs/heads/',
  'refs/heads/main',
  'main',
  'HEAD',
  'ref: refs/heads/',
  '\tHEAD\n',
  `${A}\trefs/heads/main\n`,
]
const REMOTE_LINES = [
  'origin',
  'upstream',
  '	',
  ' ',
  '\n',
  '(fetch)',
  '(push)',
  ' (fetch)\n',
  ' (push)\n',
  ' [blob:none]',
  'https://a:b@github.com/me/web.git',
  'git@github.com:you/web.git',
  '/srv/web',
  'origin	git@github.com:you/web.git (fetch)\n',
  'upstream	https://github.com/meridian/web (fetch)\n',
]
const COMMIT = [
  `tree ${A}\n`,
  `parent ${B}\n`,
  'author Ada <ada@pm.me> 1760000000 +0200\n',
  'committer Bea <b> <c@d> 1 -0000\n',
  'author ',
  'tree ',
  'committer Bea <bea@pm.me> 1760000100 -0130\n',
  'encoding UTF-8\n',
  'encoding latin1\n',
  'mergetag x\n',
  'gpgsig x\n',
  'gpgsig-sha256 x\n',
  ' x\n',
  '\n',
  '\n\n',
  'Message',
  '<',
  '>',
  ' +0200',
  '1 +0200',
  '١٢ +0200',
]
const NAMES = ['a.txt', 'b', 'a b', 'src/', '\0', '\0', '\n', '"a\\303\\251"', 'Z']
const IDENT = ['Ada', ' <ada@pm.me>', '<', '>', ' 1760000000', ' +0200', ' <> 1 +0000', 'T', 't@t.test']
const TRUTHS = ['true', 'false', '\n', 'yes', ' ']

/** The functions that read what git answers, each with what its reader looks for, for as many commands as it may run. */
const READERS: Readonly<Record<string, readonly [args: ReadonlyArray<unknown>, pieces: ReadonlyArray<string>, answers?: number]>> = {
  git: [[REPO, ['status']], NAMES],
  gitOutcome: [[REPO, ['status']], NAMES],
  gitExactly: [[REPO, ['status']], NAMES],
  patchIdsOf: [[REPO, [A]], [...IDS, ' ', '\n'], 2],
  repairWorktree: [
    [REPO, '<root>/x'],
    ['repair: ', '\n'],
  ],
  ignoredAmong: [[REPO, ['a']], NAMES],
  sameWork: [[REPO, A, B], [`040000 tree ${A}\t`, '.althar', '.althar\0', `100644 blob ${B}\t`, 'a\0', '\0', '\t', A], 4],
  commitRecord: [[REPO, A], COMMIT],
  signsCommits: [[REPO], TRUTHS],
  gitSignInFor: [
    [REPO, TARGET.url],
    ['username=', 'password=', 'me', 's3cret', '\n', '=', 'protocol=https\n', 'username=me\npassword=x\n'],
  ],
  askedRemoteTip: [[REPO, TARGET, 'main'], REF_LINES],
  remoteHasRefs: [
    [REPO, TARGET],
    ['\n', ' ', A],
  ],
  remoteHeads: [[REPO, TARGET], REF_LINES],
  branchOn: [[REPO, TARGET, 'main'], REF_LINES],
  commitsOf: [
    [REPO, ['main', 'v1', 'x y', 'HEAD']],
    [...IDS, '\n', ' missing', 'v1^{commit} missing\n'],
  ],
  currentBranch: [[REPO], ['main', '\n', 'heads/main']],
  defaultBranch: [[REPO, 'origin'], [...REF_LINES, 'origin', 'origin\n', 'refs/remotes/origin/main', 'ref: refs/heads/trunk\tHEAD\n'], 3],
  remoteUrls: [[REPO], REMOTE_LINES],
  namedRemotes: [[REPO, 'fetch'], REMOTE_LINES],
  branchRemoteIn: [[REPO, 'main', 'upstream_branch', null], REMOTE_LINES, 3],
  remoteOf: [[REPO, 'main'], REMOTE_LINES, 2],
  changedFiles: [[REPO], NAMES],
  uncommittedFiles: [[REPO], NAMES, 2],
  remoteBranches: [
    [REPO, 'origin', 'main'],
    ['main', 'a', 'B', 'release/', '10', '2', '\n', '\n', 'HEAD', 'é', 'e', 'f', 'É', '-', '_'],
  ],
  sameWorkOn: [[REPO, A, 'HEAD', [B]], [...IDS, ' ', '\n', '=', '+', `=${A}\n`, `+${B}\n`, `${A} ${B}\n`], 9],
  sameTree: [[REPO, A, B], [A, B, '\n'], 2],
}

/** What git would answer each of a reader's commands, which are then bent a little: past what no reader gets beyond. */
const WELL: Readonly<Record<string, ReadonlyArray<Said>>> = {
  patchIdsOf: [{ out: 'x' }, { out: `${B} ${A}\n${C} ${LONG}\n` }],
  sameWork: Array.from({ length: 2 }, () => [
    { out: `040000 tree ${A}\t.althar\x00100644 blob ${B}\ta\tb\x00100644 blob ${B}\t.althar2\0` },
    { out: `${C}\n` },
  ]).flat(),
  commitRecord: [
    {
      out: `tree ${A}\nparent ${B}\nparent ${C}\nauthor Ada L <ada@pm.me> 1760000000 +0200\ncommitter B <b@pm.me> 1 -0130\nencoding UTF-8\ngpgsig -\n x\n \n -\n\nFirst\n\nMore\n`,
    },
  ],
  gitSignInFor: [{ out: 'protocol=https\nhost=github.test\nusername=me\npassword=s3cret=\n' }],
  askedRemoteTip: [{ out: `${A}\trefs/heads/refs/heads/main\n${B}\trefs/heads/main\n` }],
  remoteHeads: [{ out: `${A}\trefs/heads/main\n${LONG}\trefs/heads/a/b\n${B}\trefs/heads/é x\n` }],
  branchOn: [{ out: `${A}\trefs/heads/x/refs/heads/main\n${B}\trefs/heads/main\n` }],
  commitsOf: [{ out: `${A}\nv1^{commit} missing\n${LONG}\n` }],
  defaultBranch: [{ code: 1 }, { out: 'origin\nup\n' }, { out: `ref: refs/heads/trunk\tHEAD\n${A}\tHEAD\n` }, { code: 1 }, {}],
  namedRemotes: [
    {
      out: 'origin\thttps://a:b@github.com/you/web (fetch)\norigin\t/srv/web (push)\nup\tgit@h:x/y.git (fetch) [blob:none]\nup\tgit@h:x/y.git (push)\n',
    },
  ],
  sameWorkOn: [
    ...[
      { code: 1 },
      { out: `${C}\n` },
      { out: `${B} ${A}\n${A} ${B}\n` },
      { out: `${A}\n${B}\n` },
      {},
      { out: `=${A}\n=${B}\n+${C}\n` },
      {},
    ],
    ...[A, B].flatMap((commit) => [
      { out: `${C}\nCONFLICT\n` },
      { out: `tree ${A}\nauthor A <a> 1 +0000\ncommitter A <a> 1 +0000\n\n${commit}` },
      { out: `${commit}\n` },
    ]),
    { out: `${LONG}\n` },
    { out: `${LONG}\n` },
  ],
  sameTree: [{ out: `${A}\n` }, { out: `${A}\n` }],
}

/** What identityIn asks at once, each answered by its last argument. */
const identity = (): Readonly<Record<string, Said>> => ({
  '^(user|author|committer)\\.(name|email)$': {
    out:
      (below(2) === 0 ? bent('file:.git/config\tuser.name Bea B\ncommand line:\tuser.email bea@pm.me\n', IDENT) : '') +
      text([
        'file:.git/config',
        'file:/x/y',
        'command line:',
        '\t',
        'user.name',
        'author.email',
        'Committer.Name',
        ' ',
        'T',
        't@t.test',
        '\n',
        '\n',
      ]),
  },
  GIT_AUTHOR_IDENT: { out: bent('Bea B <bea@pm.me> 1760000000 +0200\n', IDENT) },
  GIT_COMMITTER_IDENT: { out: pick([text(IDENT), 'Bea <bea@pm.me> 1 +0000\n', 'T <t@t.test> 1 +0000\n']) },
})

/** Every function's arguments where it is only failed. */
const FAILED: Readonly<Record<string, ReadonlyArray<unknown>>> = {
  gitWith: [{ GIT_X: '1' }, REPO, ['x']],
  gitOutcomeWith: [{ GIT_X: '1' }, REPO, ['x']],
  gitWithInput: [REPO, 'in', ['x']],
  blobBase64: [REPO, A],
  treeOf: [REPO],
  workTreeOf: [REPO],
  untouched: [REPO, ['diff']],
  commitTree: [REPO, A, B, 'x'],
  remoteTip: [REPO, TARGET, 'main'],
  fetchedInto: [REPO, TARGET, 'main', 'refs/x'],
  fetchInto: [REPO, TARGET, 'main', 'refs/x'],
  fetchedRefs: [REPO, TARGET, [{ from: 'a', into: 'b' }]],
  fetchSpecs: [REPO, TARGET, ['main']],
  topLevel: [REPO],
  commitOf: [REPO, 'main'],
  startRepository: [REPO],
  commitFirst: [REPO],
  cloneInto: ['<root>', 'web', TARGET],
  branchExists: [REPO, 'main'],
  fetchBranch: [REPO, 'main', 'origin'],
  fetchRemote: [REPO, 'origin'],
  addWorktree: [REPO, '<root>/x', 'x', 'main'],
  restoreWorktree: [REPO, '<root>/x', 'x'],
  trackedStatus: [REPO, 'all'],
  addReadCopy: [REPO, '<root>/copy', A, []],
  untrackedFiles: [REPO],
  isUnder: [REPO, A, B],
  inBranchOrItsRemote: [REPO, A, 'main'],
  countBetween: [REPO, A, B],
  logBetween: [REPO, A, B, '%H'],
  commitsAhead: [REPO, 'main', 'HEAD'],
  onHead: [REPO, A],
  pushTo: [REPO, TARGET, 'main', 'HEAD', null, 'main'],
  madeOnto: [REPO, A, 'HEAD', []],
  madeAgainOn: [REPO, 'main', [A]],
}

// Its paths are written as this computer's, so where they are Windows' they differ.
describe.skipIf(process.platform === 'win32')('what is made of git’s answers, as vectors', () => {
  const kept = vectors(new URL('../../../../../../apps/runtime/crates/git/tests/vectors/answers.json', import.meta.url))
  afterAll(() => vi.restoreAllMocks())
  const keep = async (name: string, one: Case) => {
    // The commands are the recorder's to hold (commandVectors.test.ts): here, only which git ran, as a case is told apart by.
    const { asked, answer } = await runCase(one, 'handed over')
    kept.vector(name, one, { asked: asked.map(({ args }) => args.slice(2)), answer })
  }

  it(
    'keeps what every function makes of a git that fails, in each way it can',
    async () => {
      const each = { ...FAILED, ...Object.fromEntries(Object.entries(READERS).map(([fn, [args]]) => [fn, args])) }
      for (const [fn, args] of Object.entries(each)) {
        assert.property(FUNCTIONS, fn)
        for (const [how, said] of Object.entries(FAILURES)) await keep(`${fn} where git ${how}`, { fn, args, said: [said] })
        // A count that isn't one is NaN here, which the Rust refuses instead.
        if (['countBetween', 'commitsAhead'].includes(fn)) continue
        await keep(`${fn} where its second git fails`, { fn, args, said: [{ out: '.git/index\n' }, { code: 128, err: 'error: no\n' }] })
      }
    },
    budget.large,
  )

  it(
    'keeps what every reader makes of answers no git would give',
    async () => {
      for (const [fn, [args, pieces, answers = 1]] of Object.entries(READERS))
        for (let at = 0; at < 40; at++)
          await keep(`${fn}, hostile ${at}`, { fn, args, said: Array.from({ length: answers }, () => ({ out: text(pieces) })) })
      for (const [fn, said] of Object.entries(WELL))
        for (let at = 0; at < 50; at++) {
          const [args, pieces] = READERS[fn]!
          await keep(`${fn}, bent ${at}`, {
            fn,
            args,
            said: said.map((one) => (one.out === undefined ? one : { out: bent(one.out, pieces) })),
          })
        }
      for (let at = 0; at < 40; at++) await keep(`identityIn, hostile ${at}`, { fn: 'identityIn', args: [REPO], env: {}, said: identity() })
      for (let at = 0; at < 40; at++)
        await keep(`committerIdentity, hostile ${at}`, { fn: 'committerIdentity', args: [REPO], env: {}, said: identity() })
      // What git says as it fails, in the words a person is told: with secrets, and lines cut anywhere.
      const words = [
        'fatal: ',
        'error: ',
        'hint: ',
        'warning: ',
        'usage: ',
        'remote: ',
        'x'.repeat(80),
        '<root>/home/',
        '<root>/home',
        'no',
        '\n',
        '\n',
      ]
      const secrets = [
        'Authorization: Basic made-up-for-a-test',
        'https://a:b@c/d',
        'https://a:b@b@c/d',
        'ghp_made_up_for_a_test',
        'ssh://git@h/x',
      ]
      for (let at = 0; at < 150; at++)
        await keep(`a failure’s words, hostile ${at}`, {
          fn: 'git',
          args: [REPO, Array.from({ length: below(4) }, () => pick(['-c', 'a.b=c', 'fetch', '-C', '--git-dir', text(secrets, 3)]))],
          said: [{ code: pick([1, 128]), err: text([...words, ...secrets]) }],
        })
      kept.kept()
    },
    budget.large,
  )
})
