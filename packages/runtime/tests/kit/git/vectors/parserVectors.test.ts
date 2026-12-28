import { mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'

import { parseRemote } from '@althar/connectors'
import { vectors } from '@althar/testing/vectors'
import { afterAll, assert, describe, it } from '@effect/vitest'

import { configuredIn, testIdentityIn, testIdentityWarning } from '../../../../src/kit/git/commitIdentity'
import {
  addressLike,
  baseBranch,
  forgetTold,
  forkOf,
  fromParent,
  onRemote,
  type Parent,
  tellOf,
  toldOf,
  workRemotes,
} from '../../../../src/kit/git/forks'
import { gitIn, hostNameOf, noGit, redactUrl, signedIn, sshEnvironment } from '../../../../src/kit/git/git'
import { gitLine, gitSummary, homeShortened, redacted, subcommandOf } from '../../../../src/kit/git/gitSaid'
import { canonicalHost } from '../../../../src/kit/git/sshHosts'
import { linkBroke, linkOf, takenFrom, worktreeAt } from '../../../../src/kit/git/worktreeLinks'
import { guard } from '../../../../src/policy/rules/pushGuard'
import { seeded, wellFormed } from './hostile'

/*
 * What kit/git reads of a text by itself: addresses, hosts, secrets, what git said, whose a commit is, a fork's remotes, and
 * the files that link a worktree to its repository; and the hooks folder a lead's git goes through, byte for byte. Kept for
 * the Rust to read the same (apps/runtime/crates/git/tests/git/vectors), on what they are made for and on pieces of it in any
 * order.
 */

const { below, pick, text, bent } = seeded(20_261_229)
const times = <T>(n: number, make: (at: number) => T) => Array.from({ length: n }, (_, at) => make(at))

const URLS = [
  'git@github.com:you/web.git',
  'https://github.com/meridian/web.git',
  'https://user:tok%40en@GitHub.com:443/a/b/c.git/',
  'https://user:p@ss@host.test/a/b',
  'ssh://git@host.test:7999/~dana/api.git',
  'ssh://git@[2001:db8::1]:22/a/b',
  'git+ssh://git@h.test/a/b',
  'git://h.test/a/b',
  'http://EXAMPLE.test/%7Eme/a%20b.git',
  'https://xn--e1afmkfd.test/a/b',
  'https://пример.test/a/б',
  'https://127.1/a/b',
  'https://host.test/a/../b/./c/d',
  'https://host.test//a//b.git?x=1#y',
  'https://host.test/a/%zz/%ff',
  'https:/host.test/a/b',
  'https:host.test/a/b',
  'file:///srv/web/api.git',
  '/srv/web.git',
  '../web.git',
  'C:\\code\\web',
  'C:/code/web',
  'c:code/web',
  'host.test:a/b',
  'host.test:/a/b.git',
  'me@host.test:a',
  'gh:me/x.git/',
  '[2001:db8::1]:a/b',
  'https://ho st.test/a/b',
  'https://host.test:99999/a/b',
  'https://host.test:/a/b',
  'https://@host.test/a/b',
  'https://me:p@ss@w@host.test/a/b@c',
  'https://me@corp.test:x@host.test/a/b',
  'ssh://me@corp@host.test:22/a/b',
  'https://:@host.test/a/b',
  ' git@github.com:you/web.git\n',
  '',
]
const URL_PIECES = [
  'https',
  'http',
  'ssh',
  'git',
  'file',
  '://',
  ':',
  '/',
  '//',
  '@',
  'me',
  'host.test',
  'GitHub.com',
  '.git',
  '.git/',
  'a',
  'b/c',
  '~x',
  '%20',
  '%2F',
  '%c3%a9',
  '%c3',
  '%',
  ':443',
  ':22',
  '[::1]',
  '?q',
  '#h',
  '..',
  'C:\\',
  'x',
  '-',
  '+',
  '\\',
]

/** Each of a token's shape, in words that say it is none: one that could be real is refused wherever it is pushed. */
const TOKENS = [
  'ghp_made_up_for_a_test',
  'github_pat_made_up_for_a_test',
  'glpat-made-up-for-a-test',
  'ATBBmade-up-for-a-test',
  'xoxb-made-up-for-a-test',
  'lin_api_madeUpOnlyForATest',
  'eyJmade-up-for.a-test-of-it.not-a-token',
  'MadeUpForATestMadeUpForATest0000',
]
const SAID = [
  'fatal: ',
  'error: ',
  'hint: ',
  'warning: ',
  'usage: git x',
  'remote: ',
  'Fatal: ',
  'x'.repeat(90),
  'fatal: Could not read from remote repository.\n',
  'Please make sure you have the correct access rights\n',
  'and the repository exists.\n',
  ' (publickey).\n',
  '/home/someone',
  '/home/someone/',
  '/home/someone-else',
  '\n',
  '\n',
]
const SECRETS = [
  'Authorization: ',
  'authorization:',
  'Basic ',
  'bearer ',
  'extraHeader=',
  'http.extraheader ',
  'GIT_CONFIG_VALUE_0=',
  'token ',
  ' ',
  '\n',
  ...TOKENS,
  'gho_',
  '.',
  'MadeUp==',
  'Word1',
  'https://',
  'me:x@',
  'ssh://git@h/x',
  'ab12'.repeat(10),
  'feature/dev-188-pass-the-persons-skills-through-and-show',
  'A'.repeat(40),
  'aB1'.repeat(14),
  '-',
  '_',
  '=',
  '/',
  "'",
  '"',
]

/** A failure of a git, its words made of these. */
const failure = () => ({
  args: times(below(5), () => pick(['-c', 'a.b=c', '--git-dir', '/x', '-C', 'fetch', 'origin', '--no-pager', '', text(SECRETS, 2)])),
  cwd: pick(['/w', '/home/someone/w', text(SAID, 2)]),
  stderr: pick([text(SAID), text([...SAID, ...SECRETS]), '', '\n \n']),
  ...(below(3) === 0 ? { reason: pick(['spawn git ENOENT', 'git said more than Althar reads.', text(SECRETS, 3), '.']) } : {}),
  ...(below(2) === 0 ? { code: pick([1, 128, 0]) } : {}),
  ...(below(4) === 0 ? { signal: 'SIGTERM' } : {}),
  ...(below(4) === 0 ? { timedOut: true, timeout: pick([60_000, 1_500, 250, 120_001]) } : {}),
})

const PATHS = [
  'you/web',
  'meridian/web',
  'Meridian/Web',
  'ninemate/web',
  'scm/meridian/web',
  'gitlab/meridian/web',
  'archive/meridian/web',
  'web',
  '~dana/api',
  'group/sub/web',
]
const HOSTS = ['github.com', 'GitHub.com', 'gitlab.com', 'host.test:7999']
const address = () => {
  const [host, path] = [pick(HOSTS), pick(PATHS)]
  return pick([
    `git@${host}:${path}.git`,
    `https://${host}/${path}`,
    `https://me:x@${host}/${path}.git`,
    `ssh://git@${host}/${path}.git`,
    `/srv/${path}`,
  ])
}
const named = () => ({ path: pick(PATHS).split('/'), ...(below(3) === 0 ? { addresses: times(below(3), address) } : {}) })
const parent = (): Parent => (below(6) === 0 ? null : { ...named(), ...(below(3) === 0 ? { source: named() } : {}) })
const remotes = () => {
  const names = ['origin', 'upstream', 'base', 'dana.v2'].filter((name) => below(4) > 0 || name === 'origin')
  return names.map((name) => ({ name, url: below(12) === 0 ? pick(URLS) : address() }))
}

const source = () =>
  below(4) === 0
    ? null
    : {
        value: pick(['T', ' T ', 't@t.test', 'ada@pm.me', '<t@t.test>', 'a@b@C.TEST', '']),
        key: pick(['user.name', 'GIT_AUTHOR_EMAIL']),
        origin: pick(['the environment', '/x/.git/config', 'command line:']),
      }
const person = () => ({
  resolved:
    below(5) === 0
      ? null
      : {
          name: pick(['T', 'Ada', ' T', '\u0085T', '\ufeffT', '']),
          email: pick(['t@t.test', 'ada@pm.me', '', 'x@y@z.test', 'a b@c.test', '@.test', '@ .test', 'a@É.TEST']),
        },
  name: source(),
  email: source(),
})

const LINK = [
  'gitdir: ',
  'gitdir:',
  '<root>/store/worktrees/task',
  '<root>/store',
  '../store/worktrees/task',
  '/gone',
  'ref: refs/heads/',
  'task',
  'other',
  '\n',
  '..',
  '.',
  '<root>/task/.git',
  '<root>/other/.git',
]

// Its paths are written as this computer's, so where they are Windows' they differ.
describe.skipIf(process.platform === 'win32')('what kit/git reads of a text, as vectors', () => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'althar-git-parsers-')))
  afterAll(() => rmSync(root, { recursive: true, force: true }))
  const kept = vectors(new URL('../../../../../../apps/runtime/crates/git/tests/vectors/parsers.json', import.meta.url))
  /** Records what a function makes of an argument, its name the function's. */
  const counts = new Map<string, number>()
  const keep = (fn: string, input: unknown, output: unknown) => {
    const at = counts.get(fn) ?? 0
    counts.set(fn, at + 1)
    const plain = JSON.stringify(output ?? null, (_, value: unknown) => (typeof value === 'string' ? wellFormed(value) : value))
    kept.vector(`${fn}/${at}`, input, JSON.parse(plain.replaceAll(root, '<root>')))
  }

  it('keeps what each makes of what it is for, and of pieces of it in any order', () => {
    const urls = [...URLS, ...times(250, () => (below(2) === 0 ? bent(pick(URLS), URL_PIECES) : text(URL_PIECES, 8)))]
    for (const url of urls) {
      keep('redactUrl', url, redactUrl(url))
      keep('hostNameOf', url, hostNameOf(url))
      keep('parseRemote', url, parseRemote(url))
    }
    // Not `constructor` and the rest of what every object of JavaScript's has, which it takes for a host of its table.
    for (const host of [
      'GitHub.com',
      'SSH.github.com',
      'altssh.GITLAB.com',
      'github.com.',
      '',
      'İ',
      ...times(20, () => text(URL_PIECES, 3)),
    ])
      keep('canonicalHost', host, canonicalHost(host))

    for (const said of times(250, () => text([...SAID, ...(below(3) === 0 ? SECRETS : [])])))
      keep('gitLine', said, gitLine(said, '/home/someone'))
    for (const said of times(400, () => text(SECRETS, 8))) keep('redacted', said, redacted(said))
    for (const [from, home] of times(100, () => [text(SAID, 5), pick(['/home/someone', '/home/someone', '/', '', 'x'])] as const))
      keep('homeShortened', { text: from, home }, homeShortened(from, home))
    for (const one of times(250, failure)) keep('gitSummary', one, gitSummary(one, '/home/someone'))
    for (const args of times(60, () =>
      times(below(6), () => pick(['-c', '-C', '--git-dir', '--work-tree', 'a=b', '-x', 'status', '', '--no-pager'])),
    ))
      keep('subcommandOf', args, subcommandOf(args))
    for (const said of times(60, () =>
      text(['fatal: ', 'not a git repository: ', 'not a git repository', '/x', '\n', 'remote: ', '(null)', ' (or any'], 6),
    ))
      keep('linkBroke', said, linkBroke(said))
    for (const code of ['ENOENT', 'EACCES', 128, undefined])
      for (const stderr of ['', 'xcode-select: note: no tools', 'invalid active developer path (/x)', 'fatal: no'])
        for (const platform of ['darwin', 'win32', 'linux', 'freebsd'] as const)
          for (const there of [true, false])
            keep('noGit', { code: code ?? null, stderr, there, platform }, noGit({ code, stderr }, there, platform))
    for (const cwd of [
      '/run/flatpak/doc',
      '/run/flatpak/doc/',
      '/run/flatpak/doc/1/a b',
      '/run/flatpak/docs',
      '/run/flatpak',
      '/x/run/flatpak/doc/1',
    ]) {
      const at = gitIn(cwd, ['status'])
      keep('gitIn', cwd, { args: at.args, home: at.cwd !== cwd })
    }
    keep('sshEnvironment', {}, sshEnvironment({}))
    keep('sshEnvironment', { FLATPAK_ID: '' }, sshEnvironment({ FLATPAK_ID: '' }))
    keep('signedIn', null, signedIn({ header: null }))
    keep('signedIn', 'A: b', signedIn({ header: 'A: b' }))

    const config = [
      'file:.git/config',
      'file:/etc/x',
      'file:',
      'command line:',
      '\t',
      '\t',
      'user.name',
      'User.Email',
      ' ',
      'Ada',
      '\n',
      '\n',
    ]
    const configured = 'file:.git/config\tuser.name Ada L\nfile:../x\tuser.email a@b\ncommand line:\tauthor.name\n'
    for (const said of times(200, (at) => (at % 2 === 0 ? bent(configured, config) : text(config)))) {
      const keys = [...configuredIn('/w/repo', said)].map(([, from]) => from)
      keep(
        'configuredIn',
        said,
        keys.toSorted((a, b) => (a.key < b.key ? -1 : 1)),
      )
    }
    for (const who of times(150, () => ({ author: person(), committer: person() })))
      keep('testIdentity', who, { in: testIdentityIn(who), warning: testIdentityWarning(who) })
  })

  it('keeps which repository each fork’s remotes make it a fork of', () => {
    for (let at = 0; at < 500; at++) {
      forgetTold()
      const list = remotes()
      const read = { path: pick(PATHS).split('/'), parent: parent() }
      const said = below(3)
      const product = pick(['github', 'gitlab', 'bitbucket_dc'] as const)
      const origin = list[0]?.url ?? ''
      // As a host's answer kept for its origin, as one given with where its paths sit, or with none.
      const place = { context: pick([[], [], ['scm'], ['gitlab']]), scm: below(2) === 0 }
      const changed = said === 0 ? tellOf(origin, read, 1, product) : null
      const fork = said === 0 ? forkOf(list) : said === 1 ? forkOf(list, read.parent, place) : forkOf(list)
      const input = {
        remotes: list,
        ...(said === 0 ? { read, scm: product === 'bitbucket_dc' } : said === 1 ? { parent: read.parent, place } : {}),
      }
      const base = pick(['origin/main', 'upstream/main', 'base/release/1', 'dana.v2/x', 'main', 'base/', 'base/a\nb'])
      keep(
        'forkOf',
        { ...input, base },
        { changed, told: toldOf(origin) ?? null, fork, fromParent: fork === null ? null : fromParent(base, fork) },
      )
    }
    for (let at = 0; at < 100; at++) {
      const [like, path, own] = [address(), pick(PATHS).split('/'), pick(PATHS).split('/')]
      const context = own.slice(0, below(3))
      keep('addressLike', { like, path, own, context }, addressLike(like, path, own, context))
    }
    for (let at = 0; at < 150; at++) {
      const names = times(below(3), () => pick(['base', 'dana.v2', 'a/b', 'a', 'origin', 'x+y', text(URL_PIECES, 2)]))
      const ref = pick([
        text(['origin', 'upstream', '/', 'main', 'base', 'a', 'b', 'dana.v2'], 6),
        `${pick(names) ?? 'origin'}/${pick(['main', 'b/c', ''])}`,
      ])
      keep(
        'onRemote',
        { ref, names },
        { on: onRemote(ref, names), base: baseBranch(ref, false, names), local: baseBranch(ref, true, names) },
      )
    }
    for (let at = 0; at < 20; at++) {
      const [list, recorded] = [remotes().slice(below(2)), times(below(4), address)]
      if (list[0] !== undefined && below(2) === 0) recorded.push(list[0].url)
      keep('workRemotes', { remotes: list, recorded }, workRemotes(list, recorded))
    }
  })

  it('keeps what a worktree’s link comes to, whatever its files say', () => {
    for (let at = 0; at < 300; at++) {
      const place = join(root, 'links')
      const whole = below(3) > 0
      const file = (well: string, pieces: ReadonlyArray<string>) => (whole ? bent(well, pieces) : text(pieces, 5))
      const files: Record<string, string> = {
        'task/.git': file('gitdir: <root>/store/worktrees/task\n', LINK),
        'store/worktrees/task/HEAD': file('ref: refs/heads/task\n', LINK),
        ...(below(4) === 0 ? {} : { 'store/worktrees/task/gitdir': file('<root>/task/.git\n', LINK) }),
        ...(below(2) === 0
          ? {
              'store/worktrees/other/HEAD': 'ref: refs/heads/other\n',
              'store/worktrees/other/gitdir': pick(['<root>/other/.git\n', '<root>/task/.git\n']),
            }
          : {}),
        ...(below(2) === 0 ? { 'other/.git': 'gitdir: <root>/store/worktrees/other\n' } : {}),
        'main/.git': file('gitdir: <root>/store\n', LINK),
        ...(below(3) === 0 ? { 'store/commondir': pick(['..\n', '.\n', '<root>/store\n', '']) } : {}),
      }
      for (const [path, said] of Object.entries(files)) {
        mkdirSync(dirname(join(place, path)), { recursive: true })
        writeFileSync(join(place, path), said.replaceAll('<root>', place))
      }
      const task = join(place, 'task')
      const link = linkOf(task)
      const branch = pick<string | false | null>(['task', 'other', false, null])
      const taken = takenFrom(task, link, join(place, 'main'), branch)
      const worktree = worktreeAt(join(task, 'deep'), place)
      // Its folder isn't in one whose name only starts as its own does.
      const beside = worktreeAt(join(task, 'deep'), join(place, 'tas'))
      keep('links', { files, branch }, JSON.parse(JSON.stringify({ link, taken, worktree, beside }).replaceAll(place, '<root>')))
      rmSync(place, { recursive: true, force: true })
    }
  })

  it('keeps the hooks folder of a lead’s git', () => {
    const { hooks, passes } = guard(root)
    const top = dirname(hooks)
    assert.strictEqual(passes, join(top, 'passes'))
    const listed = readdirSync(top, { recursive: true, encoding: 'utf8' }).toSorted()
    keep(
      'guard',
      null,
      listed.map((path) => {
        const at = statSync(join(top, path))
        return {
          path,
          mode: at.isFile() ? (at.mode & 0o777).toString(8) : null,
          text: at.isFile() ? readFileSync(join(top, path), 'utf8') : null,
        }
      }),
    )
    kept.kept()
  })
})
