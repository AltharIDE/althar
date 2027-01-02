import { budget } from '@althar/testing/budget'
import { vectors } from '@althar/testing/vectors'
import { assert, describe, it } from '@effect/vitest'
import { afterAll, vi } from 'vitest'

import { type Case, FUNCTIONS, keepAsked, PERSONS, runCase } from './gitStage'

/*
 * Every command kit/git runs, as the program itself is started: its arguments, its folder, what of git's, ssh's and the
 * locale's its environment carries, and what it reads on its input, written down by a `git` first on the PATH; how the
 * runner was asked for it and how long it could take; and what its answers came to. Kept for the Rust to run the same,
 * byte for byte (apps/runtime/crates/git/tests/git/vectors). Each function runs once with an environment full of what
 * Althar holds off, and those whose commands differ by what they are asked or answered, once for each.
 */

vi.mock('../../../../src/kit/machine/spawner', async (original) => {
  const spawner = await original<typeof import('../../../../src/kit/machine/spawner')>()
  return {
    ...spawner,
    startApart: (command: Parameters<typeof spawner.startApart>[0]) => (keepAsked(command), spawner.startApart(command)),
  }
})

const [A, B, C, D] = ['a', 'b', 'c', 'd'].map((letter) => letter.repeat(40)) as [string, string, string, string]
const SHA256 = 'e'.repeat(64)
const REPO = '<root>/repo'
const OWN = { url: 'https://github.test/me/api.git', header: null }
const SIGNED = { url: 'https://github.test/me/api.git', header: 'Authorization: Basic made-up-for-a-test' }
const FAILS = { code: 128, err: 'fatal: no\n' }
const NO = { code: 1 }
const commit = (more = '', message = 'First\n') => ({
  out: `tree ${C}\nparent ${B}\nauthor Ada <ada@pm.me> 1760000000 +0200\ncommitter Bea <bea@pm.me> 1760000100 -0130\n${more}\n${message}`,
})
const RECORD = {
  tree: C,
  parents: [B],
  author: { name: 'Ada', email: 'ada@pm.me', date: '1760000000 +0200' },
  committer: { name: 'Bea', email: 'bea@pm.me', date: '1760000100 -0130' },
  message: '# First\n\n',
  keeps: false,
  signed: false,
}
const REMOTES = 'origin\tgit@github.com:you/web.git (fetch)\norigin\tgit@github.com:you/web.git (push)\n'
const FORK = `${REMOTES}upstream\thttps://github.com/meridian/web.git (fetch)\nupstream\tno-push (push)\n`

const CASES: Readonly<Record<string, Case>> = {
  git: {
    fn: 'git',
    args: [REPO, ['status', '--short', 'it’s "here"', '', 'a\nb']],
    said: [{ out: ' M a.txt \n\n', err: 'warning: so\n' }],
  },
  'git with nothing in the environment': { fn: 'git', args: [REPO, ['status']], env: {} },
  'git in a Flatpak': { fn: 'git', args: [REPO, ['fetch']], env: { FLATPAK_ID: 'dev.althar.app', GIT_SSH_COMMAND: 'ssh -i key' } },
  'git in a picked folder': { fn: 'git', args: ['/run/flatpak/doc/1a2b/web', ['status']], env: { FLATPAK_ID: 'dev.althar.app' } },
  'git at the portal itself': { fn: 'git', args: ['/run/flatpak/doc', ['status']] },
  'git in a read copy': {
    fn: 'git',
    args: [REPO, ['status']],
    env: { ...PERSONS, GIT_CONFIG_GLOBAL: '/theirs', GIT_CONFIG_SYSTEM: '/theirs', GIT_CONFIG_PARAMETERS: "'a.b'='c'", GIT_CONFIG: '/x' },
    files: { 'repo/.git/althar-read-copy': '' },
  },
  'git in a folder of a read copy': {
    fn: 'git',
    args: ['<root>/repo/src/deep', ['status']],
    files: { 'repo/.git/althar-read-copy': '', 'repo/src/deep/x': '' },
  },
  'git in a folder of a repository': { fn: 'git', args: ['<root>/repo/src/deep', ['status']], files: { 'repo/src/deep/x': '' } },
  'a signed command in a read copy': { fn: 'remoteTip', args: [REPO, SIGNED, 'main'], files: { 'repo/.git/althar-read-copy': '' } },
  'a git that fails': { fn: 'git', args: [REPO, ['status']], said: [{ code: 128, out: 'part', err: ' error: a\nfatal: b\n' }] },
  'a git ended by a signal': { fn: 'git', args: [REPO, ['status']], said: [{ signal: 'TERM', out: 'part', err: 'so far' }] },
  'a git killed': { fn: 'gitOutcome', args: [REPO, ['status']], said: [{ signal: 'KILL', out: 'part' }] },
  'output that isn’t text': {
    fn: 'git',
    args: [REPO, ['log']],
    said: [
      {
        bytes: Buffer.from([0x20, 0x43, 0x61, 0x66, 0xe9, 0x20, 0xf0, 0x9f, 0x98, 0x0a, 0xc3, 0x28, 0xef, 0xbb, 0xbf, 0x0a]).toString(
          'base64',
        ),
      },
    ],
  },
  'output that starts with a byte order mark': { fn: 'gitExactly', args: [REPO, ['show']], said: [{ out: '\ufeffa\ufeff' }] },
  'no git here': { fn: 'git', args: [REPO, ['status']], noGit: true },
  'no git here, its outcome': { fn: 'gitOutcome', args: [REPO, ['status']], noGit: true },
  'a folder that is gone': { fn: 'git', args: ['<root>/gone', ['status']] },
  'a folder that is gone, with no git': { fn: 'git', args: ['<root>/gone', ['status']], noGit: true },
  foreground: { fn: 'foreground', args: [REPO, ['status']] },
  'foreground, on the network': { fn: 'foreground', args: [REPO, ['push', 'origin']] },
  gitWithin: { fn: 'gitWithin', args: [15_000, REPO, ['ls-remote', 'origin']], said: [{ out: `${A}\tHEAD\n` }] },
  ...Object.fromEntries(
    [
      ['fetch'],
      ['clone', 'x'],
      ['pull'],
      ['push'],
      ['ls-remote'],
      ['remote', '-v'],
      ['remote', 'update'],
      ['remote', 'show', 'origin'],
      ['submodule', 'update'],
      ['-c', 'a.b=c', 'fetch'],
      ['-C', 'fetch', 'status'],
      ['--no-pager', 'fetch'],
      ['log', 'fetch'],
      ['credential', 'fill'],
      ['archive', '--remote=x'],
      [],
    ].map((args) => [`the lane of git ${args.join(' ')}`, { fn: 'gitOutcome', args: [REPO, args] }]),
  ),
  gitOutcome: { fn: 'gitOutcome', args: [REPO, ['merge-tree']], said: [{ code: 1, out: ' conflicts \n' }] },
  gitWith: { fn: 'gitWith', args: [{ GIT_AUTHOR_NAME: 'Ada', LC_ALL: 'fr_FR', GIT_TERMINAL_PROMPT: '9' }, REPO, ['commit']] },
  gitOutcomeWith: { fn: 'gitOutcomeWith', args: [{ GIT_INDEX_FILE: '/i' }, REPO, ['diff']], said: [FAILS] },
  gitExactly: { fn: 'gitExactly', args: [REPO, ['diff']], said: [{ out: ' \n--- a\n\n' }] },
  gitWithInput: { fn: 'gitWithInput', args: [REPO, 'a\0é\n', ['mktree', '-z']], said: [{ out: `${A}\n` }] },
  'gitWithInput of nothing': { fn: 'gitWithInput', args: [REPO, '', ['mktree', '-z']] },
  looking: { fn: 'looking', args: [REPO, ['status']] },
  untouched: { fn: 'untouched', args: [REPO, ['diff', '--stat']], said: [{ out: '.git/index\n' }, { out: 'a.txt | 1 +\n' }] },
  'untouched, with an index elsewhere': {
    fn: 'untouched',
    args: [REPO, ['diff']],
    said: [{ out: '<root>/home/index\n' }],
    files: { 'home/index': 'x' },
  },
  'untouched, with no index yet': { fn: 'untouched', args: [REPO, ['diff']], said: [{ out: '.git/none\n' }] },
  'untouched, where it isn’t a repository': { fn: 'untouched', args: [REPO, ['diff']], said: [FAILS] },
  'mending, as nothing broke': { fn: 'mending', args: [REPO, '<root>', true, ['status']], said: [FAILS] },
  'mending, and it did': {
    fn: 'mending',
    args: [`${REPO}/deep`, '<root>/repo/', true, ['status']],
    said: [{ code: 128, err: 'fatal: not a git repository: /x/.git/worktrees/t\n' }, { out: 'clean\n' }],
    files: { 'repo/deep/a': '' },
  },
  'mending, and it didn’t': {
    fn: 'mending',
    args: [REPO, REPO, false, ['status']],
    said: [{ code: 128, err: 'fatal: not a git repository: (null)\n' }],
  },
  'mending, asked of another folder': {
    fn: 'mending',
    args: [REPO, '<root>/rep', true, ['status']],
    said: [{ code: 128, err: 'fatal: not a git repository: /x/.git/worktrees/t\n' }],
  },
  'mending, once': {
    fn: 'mending',
    args: [REPO, REPO, true, ['status']],
    said: Array.from({ length: 3 }, () => ({ code: 128, err: 'fatal: not a git repository: /x/.git/worktrees/t\n' })),
  },
  blobBase64: { fn: 'blobBase64', args: [REPO, 'HEAD:a.png'], said: [{ bytes: Buffer.from([0, 255, 10, 200, 13]).toString('base64') }] },
  'blobBase64 of so many bytes': { fn: 'blobBase64', args: [REPO, A, 20_000_001] },
  'blobBase64 of few bytes': { fn: 'blobBase64', args: [REPO, A, 10], said: [FAILS] },
  patchIdsOf: {
    fn: 'patchIdsOf',
    args: [REPO, [A, B]],
    said: [{ out: `commit ${A}\n\ndiff --git a/x b/x\n é\r\n` }, { out: `${C} ${A}\n${D} ${B}\n` }],
  },
  'patchIdsOf nothing': { fn: 'patchIdsOf', args: [REPO, []] },
  repairWorktree: { fn: 'repairWorktree', args: [REPO, '<root>/task'], said: [{ out: 'repair: gitdir\n', err: ' and so\n' }] },
  'repairWorktree, failing': { fn: 'repairWorktree', args: [REPO, '<root>/task'], said: [FAILS] },
  ignoredAmong: { fn: 'ignoredAmong', args: [REPO, ['dist/a', '-n', 'é b']], said: [{ out: 'dist/a\0é b\0' }] },
  'ignoredAmong, none': { fn: 'ignoredAmong', args: [REPO, ['a']], said: [NO] },
  'ignoredAmong, failing': { fn: 'ignoredAmong', args: [REPO, ['a']], said: [FAILS] },
  'ignoredAmong nothing': { fn: 'ignoredAmong', args: [REPO, []] },
  treeOf: { fn: 'treeOf', args: [REPO], said: [{ out: '.git/index\n' }, {}, { out: `${A}\n` }] },
  'treeOf, failing': { fn: 'treeOf', args: [REPO], said: [{ out: '.git/index\n' }, FAILS] },
  workTreeOf: { fn: 'workTreeOf', args: [REPO], said: [{ out: '.git/index\n' }, {}, {}, { out: `${A}\n` }] },
  sameWork: {
    fn: 'sameWork',
    args: [REPO, A, 'HEAD'],
    said: [
      { out: `040000 tree ${B}\t.althar\x00100644 blob ${C}\ta\tb\0` },
      { out: `${D}\n` },
      { out: `100644 blob ${C}\ta\tb\0` },
      { out: `${D}\n` },
    ],
  },
  commitTree: { fn: 'commitTree', args: [REPO, C, B, '-m “Snapshot”\n'], said: [{ out: `${A}\n` }] },
  commitRecord: { fn: 'commitRecord', args: [REPO, A], said: [commit('gpgsig -----BEGIN\n x\n')] },
  'commitRecord, not read': { fn: 'commitRecord', args: [REPO, A], said: [{ out: 'tree\n' }] },
  signsCommits: { fn: 'signsCommits', args: [REPO], said: [{ out: 'true\n' }] },
  recommit: { fn: 'recommit', args: [REPO, RECORD, [A, D], '# First\n\n'], said: [{ out: `${B}\n` }] },
  'recommit, signed': { fn: 'recommit', args: [REPO, RECORD, [], 'é', true], said: [{ out: `${B}\n` }] },
  gitSignInFor: {
    fn: 'gitSignInFor',
    args: [REPO, 'https://GitHub.test:8443/me/a%20b.git?x=1#y'],
    said: [{ out: 'protocol=https\nusername=me\npassword=p=é\n' }],
  },
  'gitSignInFor, at the usual port': { fn: 'gitSignInFor', args: [REPO, 'https://github.test:443'], said: [FAILS] },
  'gitSignInFor, with a name in it': { fn: 'gitSignInFor', args: [REPO, 'https://me@github.test/x'] },
  remoteTip: { fn: 'remoteTip', args: [REPO, SIGNED, 'main'], said: [{ out: `${A}\trefs/heads/main\n` }] },
  'remoteTip, failing': { fn: 'remoteTip', args: [REPO, OWN, 'main'], said: [FAILS] },
  askedRemoteTip: {
    fn: 'askedRemoteTip',
    args: [REPO, OWN, 'main'],
    said: [{ out: `${A}\trefs/heads/refs/heads/main\n${B}\trefs/heads/main\n` }],
  },
  'askedRemoteTip, where it hasn’t it': {
    fn: 'askedRemoteTip',
    args: [REPO, OWN, 'main'],
    said: [{ out: `${A}\trefs/heads/refs/heads/main\n` }],
  },
  remoteHasRefs: { fn: 'remoteHasRefs', args: [REPO, SIGNED], said: [{ out: `${A}\tHEAD\n` }] },
  fetchedInto: { fn: 'fetchedInto', args: [REPO, SIGNED, 'a/b', 'refs/althar/x'], said: [{}, { out: `${A}\n` }] },
  fetchInto: { fn: 'fetchInto', args: [REPO, OWN, 'main', 'refs/althar/x'], said: [FAILS] },
  fetchedRefs: {
    fn: 'fetchedRefs',
    args: [
      REPO,
      SIGNED,
      [
        { from: 'refs/pull/1/head', into: 'refs/althar/pr/1' },
        { from: A, into: 'refs/x' },
      ],
    ],
  },
  remoteHeads: { fn: 'remoteHeads', args: [REPO, SIGNED], said: [{ out: `${A}\trefs/heads/main\n${SHA256}\trefs/heads/a/b\n` }] },
  branchOn: { fn: 'branchOn', args: [REPO, SIGNED, 'main'], said: [{ out: `${A}\trefs/heads/refs/heads/main\n${B}\trefs/heads/main\n` }] },
  'branchOn, unasked': { fn: 'branchOn', args: [REPO, OWN, 'main'], said: [FAILS] },
  fetchSpecs: { fn: 'fetchSpecs', args: [REPO, SIGNED, ['+refs/tags/*:refs/tags/*', 'main']] },
  topLevel: { fn: 'topLevel', args: [REPO], said: [{ out: '/x y\n' }] },
  commitOf: { fn: 'commitOf', args: [REPO, 'main~1'], said: [NO] },
  commitsOf: {
    fn: 'commitsOf',
    args: [REPO, ['main', 'no way', 'HEAD', 'main', 'a:b', '^x', 'v1']],
    said: [{ out: `${A}\nHEAD^{commit} missing\n${A}\n${B}\n` }],
  },
  'commitsOf, failing': { fn: 'commitsOf', args: [REPO, ['main', 'v1']], said: [FAILS] },
  'commitsOf nothing git would read': { fn: 'commitsOf', args: [REPO, ['', 'a b']] },
  startRepository: { fn: 'startRepository', args: [REPO] },
  'startRepository, for no one': { fn: 'startRepository', args: [REPO], said: [{}, FAILS] },
  commitFirst: { fn: 'commitFirst', args: [REPO], said: [{ out: 'Ada <ada@pm.me> 1 +0000\n' }] },
  cloneInto: { fn: 'cloneInto', args: ['<root>', '--web', SIGNED] },
  branchExists: { fn: 'branchExists', args: [REPO, 'a/b'] },
  'branchExists, and doesn’t': { fn: 'branchExists', args: [REPO, 'a/b'], said: [NO] },
  currentBranch: { fn: 'currentBranch', args: [REPO], said: [{ out: 'main\n' }] },
  'currentBranch, detached': { fn: 'currentBranch', args: [REPO], said: [NO] },
  defaultBranch: { fn: 'defaultBranch', args: [REPO], said: [{ out: 'refs/remotes/origin/release/1\n' }] },
  'defaultBranch, asked of its remote': {
    fn: 'defaultBranch',
    args: [REPO, 'up'],
    said: [NO, { out: 'origin\nup\n' }, { out: `ref: refs/heads/trunk\tHEAD\n${A}\tHEAD\n` }],
  },
  'defaultBranch, its remote not answering': {
    fn: 'defaultBranch',
    args: [REPO],
    said: [NO, { out: 'origin\n' }, FAILS, NO, NO, {}],
  },
  'defaultBranch, with no remote nor usual name': { fn: 'defaultBranch', args: [REPO], said: [NO, { out: 'other\n' }, NO, NO, NO, NO] },
  fetchBranch: { fn: 'fetchBranch', args: [REPO, 'a/b'] },
  'fetchBranch of another remote': { fn: 'fetchBranch', args: [REPO, 'main', 'up'], said: [FAILS] },
  fetchRemote: { fn: 'fetchRemote', args: [REPO, 'up'] },
  remoteUrls: {
    fn: 'remoteUrls',
    args: [REPO],
    said: [{ out: `${REMOTES}x\thttps://a:b@c.test/d (fetch)\ny\thttps://c.test/d (fetch)\n` }],
  },
  namedRemotes: { fn: 'namedRemotes', args: [REPO], said: [{ out: FORK }] },
  'namedRemotes it pushes to': { fn: 'namedRemotes', args: [REPO, 'push'], said: [{ out: FORK }] },
  'branchRemoteIn a fork, to its parent': { fn: 'branchRemoteIn', args: [REPO, 'main', 'upstream_branch', null], said: [{ out: FORK }] },
  'branchRemoteIn a fork': { fn: 'branchRemoteIn', args: [REPO, 'main', null, null], said: [{ out: FORK }] },
  'branchRemoteIn a fork whose parent is no remote': {
    fn: 'branchRemoteIn',
    args: [REPO, 'main', 'upstream_branch', { url: 'https://github.com/you/web', parent: ['meridian', 'web'] }],
    said: [{ out: REMOTES }],
  },
  'branchRemoteIn no fork': {
    fn: 'branchRemoteIn',
    args: [REPO, 'main', 'upstream_branch', null],
    said: [{ out: REMOTES }, { out: REMOTES }, { out: 'origin\n' }],
  },
  remoteOf: { fn: 'remoteOf', args: [REPO, 'main'], said: [{ out: FORK }, { out: 'upstream\n' }] },
  'remoteOf, following none': { fn: 'remoteOf', args: [REPO, 'main'], said: [{ out: FORK }, { out: '.\n' }] },
  'remoteOf the only one': { fn: 'remoteOf', args: [REPO, 'main'], said: [{ out: 'up\t/x (fetch)\n' }, FAILS] },
  'remoteOf several': { fn: 'remoteOf', args: [REPO, 'main'], said: [{ out: 'up\t/x (fetch)\non\t/y (fetch)\n' }, {}] },
  addWorktree: { fn: 'addWorktree', args: [REPO, '<root>/task', 'althar/a', 'origin/main'] },
  addDetachedWorktree: { fn: 'addDetachedWorktree', args: [REPO, '<root>/task', A] },
  restoreWorktree: { fn: 'restoreWorktree', args: [REPO, '<root>/task', 'althar/a'] },
  'restoreWorktree, failing first': { fn: 'restoreWorktree', args: [REPO, '<root>/task', 'althar/a'], said: [FAILS] },
  restoreDetachedWorktree: { fn: 'restoreDetachedWorktree', args: [REPO, '<root>/task', A] },
  trackedStatus: { fn: 'trackedStatus', args: [REPO], said: [{ out: ' M a\n' }] },
  'trackedStatus, with submodules': { fn: 'trackedStatus', args: [REPO, 'dirty'] },
  addReadCopy: {
    fn: 'addReadCopy',
    args: [
      REPO,
      '<root>/copies/one',
      A,
      [
        ['refs/althar/base', B],
        ['refs/althar/head', A],
      ],
    ],
    said: [{ out: '.git/objects\n' }],
  },
  'addReadCopy of SHA-256': { fn: 'addReadCopy', args: [REPO, '<root>/copy', SHA256, []], said: [{ out: '/elsewhere/objects\n' }] },
  'addReadCopy, failing': { fn: 'addReadCopy', args: [REPO, '<root>/copy', A, []], said: [{ out: '.git/objects\n' }, FAILS] },
  'addReadCopy where something is': { fn: 'addReadCopy', args: [REPO, REPO, A, []] },
  changedFiles: { fn: 'changedFiles', args: [REPO], said: [{ out: 'b\0a "q"\0é\nx\0Z\0' }] },
  untrackedFiles: { fn: 'untrackedFiles', args: [REPO], said: [{ out: 'b\0' }] },
  uncommittedFiles: { fn: 'uncommittedFiles', args: [REPO], said: [{ out: 'b\0a\0' }, { out: 'c\0b\0' }] },
  isUnder: { fn: 'isUnder', args: [REPO, A, B] },
  'isUnder a branch': { fn: 'isUnder', args: [REPO, A, 'main'], said: [NO] },
  inBranchOrItsRemote: {
    fn: 'inBranchOrItsRemote',
    args: [REPO, A, 'main'],
    said: [NO, { out: 'refs/remotes/up/main\n' }, {}],
  },
  'inBranchOrItsRemote, following none': {
    fn: 'inBranchOrItsRemote',
    args: [REPO, A, 'main'],
    said: [NO, {}, { out: REMOTES }, {}, NO],
  },
  countBetween: { fn: 'countBetween', args: [REPO, A, B], said: [{ out: '12\n' }] },
  'countBetween names': { fn: 'countBetween', args: [REPO, 'main', 'HEAD'], said: [{ out: '0\n' }] },
  logBetween: { fn: 'logBetween', args: [REPO, A, B, '%H %s'], said: [{ out: `${B} é\n` }] },
  commitsAhead: { fn: 'commitsAhead', args: [REPO, 'main'], said: [{ out: '3\n' }] },
  onHead: { fn: 'onHead', args: [REPO, A] },
  pushTo: { fn: 'pushTo', args: [REPO, SIGNED, 'a/b', 'HEAD', null, 'a/b'] },
  'pushTo, over what is there': { fn: 'pushTo', args: [REPO, OWN, 'a', A, B, 'their/branch'], said: [{}, FAILS] },
  'pushTo, failing': { fn: 'pushTo', args: [REPO, SIGNED, 'a', 'HEAD', null, 'a'], said: [FAILS] },
  remoteBranches: { fn: 'remoteBranches', args: [REPO, 'up', 'main'], said: [{ out: 'HEAD\nrelease/2\nmain\nZeta\nalpha\nrelease/10\n' }] },
  sameWorkOn: {
    fn: 'sameWorkOn',
    args: [REPO, A, 'HEAD', [B]],
    said: [NO, { out: `${D}\n` }, { out: `${B} ${C}\n${C} ${D}\n` }, { out: `${B}\n` }],
  },
  madeOnto: {
    fn: 'madeOnto',
    args: [REPO, A, 'HEAD', []],
    said: [
      NO,
      { out: `${D}\n` },
      { out: `${B} ${C}\n` },
      { out: `${A}\n` },
      {},
      { out: `=${B}\n+${C}\n` },
      {},
      { out: `${D}\nmore\n` },
      commit(),
      { out: `${D}\n` },
      { out: `${D}\n` },
      { out: `${D}\n` },
      { out: 'true\n' },
      { out: `${D}\n` },
      commit('gpgsig x\n'),
      { out: `${SHA256}\n` },
    ],
  },
  madeAgainOn: { fn: 'madeAgainOn', args: [REPO, 'main', [A]], said: [NO, { out: `${D}\n` }, commit(), { out: `${B}\n` }] },
  'madeAgainOn, with one that keeps': {
    fn: 'madeAgainOn',
    args: [REPO, 'main', [A]],
    said: [NO, { out: `${D}\n` }, commit('mergetag x\n')],
  },
  sameTree: { fn: 'sameTree', args: [REPO, A, 'HEAD'], said: [{ out: D }, { out: D }] },
  committerIdentity: {
    fn: 'committerIdentity',
    args: [REPO],
    env: { GIT_AUTHOR_NAME: 'T', GIT_CONFIG_COUNT: '0', GIT_AUTHOR_DATE: 'now' },
    said: {
      '^(user|author|committer)\\.(name|email)$': { out: 'file:.git/config\tuser.name Bea\nfile:/etc/x\tuser.email bea@pm.me\n' },
      GIT_AUTHOR_IDENT: { out: 'T <bea@pm.me> 1760000000 +0200\n' },
      GIT_COMMITTER_IDENT: { out: 'Bea <bea@pm.me> 1760000000 +0200\n' },
    },
  },
  identityIn: { fn: 'identityIn', args: [REPO], env: {}, said: { GIT_AUTHOR_IDENT: FAILS, GIT_COMMITTER_IDENT: FAILS } },
  sshHostName: { fn: 'sshHostName', args: ['Work-Box'], said: [{ out: 'user git\nhostname GitHub.com\nport 22\n' }] },
  'sshHostName, failing': { fn: 'sshHostName', args: ['work-box'], said: [{ code: 255, out: 'hostname github.com\n' }] },
  'sshHostName of an option': { fn: 'sshHostName', args: ['-oProxyCommand=x'] },
  reachedRemote: {
    fn: 'reachedRemote',
    args: ['git@work-box:me/api.git', ['github.com']],
    said: [{ out: 'hostname ssh.github.com\n' }],
  },
}

// No fake git on Windows, whose runner starts no shell script: its commands are the same but for what the platform changes.
describe.skipIf(process.platform === 'win32')('the commands git is run with, as vectors', () => {
  const kept = vectors(new URL('../../../../../../apps/runtime/crates/git/tests/vectors/commands.json', import.meta.url))
  afterAll(() => vi.restoreAllMocks())

  it(
    'keeps what every function starts, and what it makes of the answers',
    async () => {
      const run = new Set(Object.values(CASES).map((one) => one.fn))
      assert.deepStrictEqual(
        Object.keys(FUNCTIONS).filter((name) => !run.has(name)),
        [],
        'every function has a case',
      )
      for (const [name, one] of Object.entries(CASES)) kept.vector(name, one, await runCase(one, 'recorded'))
      kept.kept()
    },
    budget.large,
  )
})
