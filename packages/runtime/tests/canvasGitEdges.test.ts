import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, realpathSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'

import { ConnectorFailed } from '@althar/connectors'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { commitCanvas, folderPath, problemIn, refuse, remoteForSave, safePath, stageCanvas } from '../src/canvasGit'
import type { Connections } from '../src/Connections'
import { GitFailed } from '../src/errors'
import { repository } from './support'

/*
 * Saving a canvas to git, where it can't go as asked (canvasGit.ts): what each step's failure says, by what the host or
 * git said of it; names git or another system would read as something else; a folder whose parent is a file or a link;
 * new files landing on several of someone else's; a repository that hashes with SHA-256; and a remote to save to where
 * no code host is connected: none, a pull request it can't open, or a plain one, its address as the checkout reads it.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd })
    .toString()
    .trim()

const failed = (stderr: string) => new GitFailed({ args: ['push'], cwd: '/w', stderr })

const text = (path: string, body: string) => ({ path, bytes: new TextEncoder().encode(body) })

/** Why a save was refused, in its words. */
const refusal = <A, E, R>(effect: Effect.Effect<A, E, R>) =>
  Effect.map(Effect.flip(effect), (error) => (error as { readonly message: string }).message)

/** Connections where no code host is connected for any remote. */
const unhosted = { hostOf: () => Effect.succeed(null) } as unknown as typeof Connections.Service

describe('what a failed save says', () => {
  it('says the host’s or git’s reason where it knows one, else where it couldn’t reach', () => {
    assert.strictEqual(problemIn('web', 'main', 'push', refuse('As refused.')), 'As refused.')
    assert.strictEqual(
      problemIn('web', 'main', 'connect', new ConnectorFailed({ product: 'github', reason: 'unauthorized', message: 'Bad token' })),
      'Sign in to web’s code host again, then try saving.',
    )
    assert.strictEqual(
      problemIn('web', 'main', 'push', failed('remote: error: GH006: Protected branch update failed')),
      'web’s main is protected. Save it in a pull request instead.',
    )
    assert.strictEqual(
      problemIn('web', 'main', 'fetch', failed('fatal: Authentication failed for https://example.test/web')),
      'Couldn’t fetch to web. Check your git sign-in and try again.',
    )
    assert.strictEqual(
      problemIn('web', 'main', 'push', failed(' ! [rejected] main -> main (non-fast-forward)')),
      'web’s main changed while Althar was saving. Try again.',
    )
    assert.strictEqual(
      problemIn('web', 'main', 'push', failed(' ! [remote rejected] main -> main (pre-receive hook declined)')),
      'web refused the push to main. Check the branch’s rules and your write access, then try again.',
    )
    // A protected branch only says so as it pushes; else, where it was going.
    assert.match(problemIn('web', 'main', 'fetch', failed('GH006: Protected branch')), /^Couldn’t fetch from web\. Check that/)
    assert.match(problemIn('web', 'main', 'connect', new Error('down')), /^Couldn’t connect to web\./)
    assert.match(problemIn('web', 'main', 'commit', failed('')), /^Couldn’t commit in web\./)
    assert.match(
      problemIn('web', 'main', 'push', new ConnectorFailed({ product: 'github', reason: 'unreachable', message: 'down' })),
      /^Couldn’t push to web\./,
    )
  })

  it('knows a folder without its trailing slash, and names no system would read as its own', () => {
    assert.strictEqual(folderPath('site/'), 'site')
    assert.isTrue(safePath('site/index.html'))
    for (const unsafe of ['site/.git', 'con.txt', 'a//b', 'name.', 'a:b', 'GIT~1', '..']) assert.isFalse(safePath(unsafe), unsafe)
  })
})

describe('staging a canvas where it can’t go', () => {
  it.effect('refuses names git can’t keep safely, in the folder, the files or where it was before', () =>
    Effect.gen(function* () {
      const root = repository()
      const unsafe = 'A file or folder name can’t be saved safely in git. Rename it and try again.'
      assert.strictEqual(yield* refusal(stageCanvas(root, 'site/.git', null, [text('a.html', 'a')])), unsafe)
      assert.strictEqual(yield* refusal(stageCanvas(root, 'site', null, [text('nul.html', 'a')])), unsafe)
      assert.strictEqual(yield* refusal(stageCanvas(root, 'site', { path: 'old?', files: [] }, [text('a.html', 'a')])), unsafe)
    }),
  )

  it.effect.skipIf(process.platform === 'win32')('refuses a folder whose parent is a file or a link', () =>
    Effect.gen(function* () {
      const root = repository()
      writeFileSync(join(root, 'notes'), 'a file\n')
      assert.strictEqual(
        yield* refusal(stageCanvas(root, 'notes/site', null, [text('a.html', 'a')])),
        'A parent of notes/site is a link or a file. Pick another folder.',
      )
      mkdirSync(join(root, 'real'))
      symlinkSync(join(root, 'real'), join(root, 'linked'))
      assert.strictEqual(
        yield* refusal(stageCanvas(root, 'linked/site', null, [text('a.html', 'a')])),
        'A parent of linked/site is a link or a file. Pick another folder.',
      )
    }),
  )

  it.effect('refuses new files landing on several someone else put beside its own', () =>
    Effect.gen(function* () {
      const root = repository()
      const first = [text('index.html', '<p>one</p>')]
      yield* stageCanvas(root, 'site', null, first)
      yield* commitCanvas(root, 'Save the site')
      writeFileSync(join(root, 'site', 'a.css'), 'theirs\n')
      writeFileSync(join(root, 'site', 'b.css'), 'theirs\n')
      git(root, 'add', '.')
      git(root, 'commit', '-q', '-m', 'Theirs')
      assert.strictEqual(
        yield* refusal(stageCanvas(root, 'site', { path: 'site', files: first }, [...first, text('a.css', 'mine'), text('b.css', 'mine')])),
        'This version would write over site/a.css, site/b.css, which someone else put in git. Rename them in the artifact, or move theirs aside, then save again.',
      )
    }),
  )

  it.effect('knows its own files in a repository that hashes with SHA-256', () =>
    Effect.gen(function* () {
      const root = realpathSync(mkdtempSync(join(tmpdir(), 'althar-sha256-')))
      git(root, 'init', '-q', '--object-format=sha256', '-b', 'main')
      writeFileSync(join(root, 'README.md'), '# Meridian\n')
      git(root, 'add', '.')
      git(root, 'commit', '-q', '-m', 'Start')
      const first = [text('index.html', '<p>one</p>'), text('old.css', 'old')]
      yield* stageCanvas(root, 'site', null, first)
      yield* commitCanvas(root, 'Save the site')
      // Its own files as it wrote them: the next version replaces one and removes the other, nothing refused.
      yield* stageCanvas(root, 'site', { path: 'site', files: first }, [text('index.html', '<p>two</p>')])
      yield* commitCanvas(root, 'Save it again')
      assert.deepStrictEqual(git(root, 'ls-tree', '-r', '--name-only', 'HEAD', 'site/').split('\n'), ['site/index.html'])
      assert.strictEqual(git(root, 'show', 'HEAD:site/index.html'), '<p>two</p>')
    }),
  )
})

describe('a remote to save a canvas to, no code host connected', () => {
  it.effect('asks for an origin where there is none, and a connected host for a pull request', () =>
    Effect.gen(function* () {
      const root = repository()
      assert.strictEqual(
        yield* refusal(remoteForSave(unhosted, root, 'web', 'main')),
        'Add an origin remote to web on this device, then try saving again.',
      )
      git(root, 'remote', 'add', 'origin', 'https://example.test/acme/web.git')
      assert.strictEqual(
        yield* refusal(remoteForSave(unhosted, root, 'web', 'pr')),
        'Connect web’s code host in Settings, then try saving in a pull request again.',
      )
    }),
  )

  it.effect('saves to its main branch at origin, a folder named relatively read from the checkout, an address as it is', () =>
    Effect.gen(function* () {
      const root = repository()
      const bare = join(dirname(root), `${root.split('/').at(-1)}-remote.git`)
      execFileSync('git', ['clone', '-q', '--bare', root, bare])
      git(root, 'remote', 'add', 'origin', `../${bare.split('/').at(-1)}`)
      git(root, 'remote', 'set-url', '--push', 'origin', 'ssh://git@example.test/acme/web.git')
      git(root, 'fetch', '-q', 'origin')
      const remote = yield* remoteForSave(unhosted, root, 'web', 'main')
      assert.deepStrictEqual(remote, {
        branch: 'main',
        fetch: { url: bare, header: null },
        target: { url: 'ssh://git@example.test/acme/web.git', header: null },
        hosted: null,
      })
    }),
  )
})
