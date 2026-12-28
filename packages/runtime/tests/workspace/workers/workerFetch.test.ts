import { execFileSync } from 'node:child_process'

import { makeFakeService } from '@althar/connectors/testing'
import { cantFetchWords } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { TestClock } from 'effect/testing'

import { accessOf, ACCESS_STANDS, fetchSourceOf, httpsOf, keptAccess, REFUSAL_STANDS } from '../../../src/workspace/workers/workerFetch'
import { connect, runtimeWith } from '../../support/changesSupport'
import { repository } from '../../support/support'

/*
 * Where a worker fetches a task's repository from, and its check of a project's repositories: the code host's address as
 * the workspace's connection names it, the host's name and its commands that sign a computer's git in, or the remote's own
 * address where no connection knows it; and each check kept, as lists show it, asked again behind them where it is old.
 */

const remoteIn = (url: string) => {
  const path = repository()
  execFileSync('git', ['remote', 'add', 'origin', url], { cwd: path })
  // None of this computer's own credential helpers: a test never reads a sign-in of the person's.
  execFileSync('git', ['config', 'credential.helper', ''], { cwd: path })
  return path
}

describe('where a worker fetches a repository from', () => {
  it.live('is its code host’s address as the connection names it, with the host and how to sign a computer in to it', () => {
    const github = makeFakeService({
      pushUrl: (path) => `https://git.meridian.dev/${path.join('/')}.git`,
      pushHeader: 'Authorization: Basic eDp5',
    })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      yield* connect('github', 'https://git.meridian.dev/')
      // An SSH remote here: the worker fetches over HTTPS, which `gh auth setup-git` signs it in for.
      const source = yield* fetchSourceOf(remoteIn('git@git.meridian.dev:meridian/api.git'))
      assert.deepStrictEqual(source, {
        url: 'https://git.meridian.dev/meridian/api.git',
        remote: 'origin',
        repository: 'meridian/api',
        host: 'GitHub',
        signIn: ['gh auth login', 'gh auth setup-git'],
        // The connection's sign-in, lent to the worker's git for each fetch: it needs none of its own.
        header: 'Authorization: Basic eDp5',
      })
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('is the remote’s own address where no connection knows it, and none where it has no remote a worker fetches from', () =>
    Effect.gen(function* () {
      const url = 'https://git.example.com/team/app.git'
      assert.deepStrictEqual(yield* fetchSourceOf(remoteIn(url)), { url, remote: 'origin', repository: url })
      assert.isNull(yield* fetchSourceOf(repository()))
      assert.isNull(yield* fetchSourceOf(remoteIn('/a/folder/here')))
    }).pipe(Effect.provide(runtimeWith({}))),
  )
})

describe('the sign-in a worker borrows', () => {
  it.live('is the workspace’s own git’s where no connection reaches the repository, over HTTPS; none where it has none', () =>
    Effect.gen(function* () {
      // The workspace's git signs in to its host by a credential helper, as `gh auth setup-git` or the keychain's does.
      const signed = remoteIn('git@git.example.com:team/app.git')
      execFileSync('git', ['config', '--add', 'credential.helper', '!f() { echo username=someone; echo password=secret; }; f'], {
        cwd: signed,
      })
      assert.deepStrictEqual(yield* fetchSourceOf(signed), {
        url: 'https://git.example.com/team/app.git',
        remote: 'origin',
        repository: 'git@git.example.com:team/app.git',
        header: `Authorization: Basic ${Buffer.from('someone:secret').toString('base64')}`,
      })
      // None to lend: the remote as written, which the worker reaches with its own sign-in.
      const own = 'git@git.example.com:team/other.git'
      assert.deepStrictEqual(yield* fetchSourceOf(remoteIn(own)), { url: own, remote: 'origin', repository: own })
    }).pipe(Effect.provide(runtimeWith({}))),
  )

  it.live('names a host Althar knows with no connection, over HTTPS where its commands sign a computer in for that', () =>
    Effect.gen(function* () {
      // Nothing to lend for an SSH remote of a hosted service: the worker fetches over HTTPS, which the commands its
      // check says sign it in for, so running them is what lets it.
      assert.deepStrictEqual(yield* fetchSourceOf(remoteIn('git@github.com:meridian/api.git')), {
        url: 'https://github.com/meridian/api.git',
        remote: 'origin',
        repository: 'meridian/api',
        host: 'GitHub',
        signIn: ['gh auth login', 'gh auth setup-git'],
      })
    }).pipe(Effect.provide(runtimeWith({}))),
  )

  it('is asked for at a remote’s address over HTTPS', () => {
    assert.strictEqual(httpsOf('git@github.com:meridian/api.git'), 'https://github.com/meridian/api.git')
    assert.strictEqual(httpsOf('ssh://git@git.example.com:2222/team/app.git'), 'https://git.example.com/team/app.git')
    assert.strictEqual(httpsOf('ssh://me@corp@git.example.com/team/app.git'), 'https://git.example.com/team/app.git')
    assert.strictEqual(httpsOf('https://github.com/meridian/api.git'), 'https://github.com/meridian/api.git')
    assert.isUndefined(httpsOf('/a/folder/here'))
    assert.isUndefined(httpsOf('file:///a/folder'))
  })
})

describe('a worker that can’t fetch', () => {
  it('says so with git’s words and the commands that sign it in, in order', () => {
    const github = { repository: 'meridian/api', host: 'GitHub', signIn: ['gh auth login', 'gh auth setup-git'] }
    assert.strictEqual(
      cantFetchWords('hermes-box', {
        ...github,
        problem: 'fatal: could not read Username for ‘https://github.com’: terminal prompts disabled.\n',
      }),
      'hermes-box can’t fetch meridian/api from GitHub: fatal: could not read Username for ‘https://github.com’: terminal prompts disabled. Sign its git in there: run gh auth login, then gh auth setup-git.',
    )
    assert.strictEqual(
      cantFetchWords('hermes-box', { repository: 'https://git.example.com/a.git', problem: '' }),
      'hermes-box can’t fetch https://git.example.com/a.git. Sign its git in to the code host there, with a credential helper or an SSH key the host accepts.',
    )
  })

  it('is said in its check as the project’s, with how to sign it in; one that can, without', () => {
    const source = { repository: 'meridian/api', host: 'GitHub', signIn: ['gh auth login', 'gh auth setup-git'] }
    assert.deepStrictEqual(accessOf('proj_1', source, { fetches: false, problem: 'Repository not found.' }), {
      projectId: 'proj_1',
      repository: 'meridian/api',
      host: 'GitHub',
      fetches: false,
      problem: 'Repository not found.',
      signIn: ['gh auth login', 'gh auth setup-git'],
    })
    assert.deepStrictEqual(accessOf('proj_1', source, { fetches: true }), {
      projectId: 'proj_1',
      repository: 'meridian/api',
      host: 'GitHub',
      fetches: true,
    })
  })
})

describe('a worker’s check of a project, as lists show it', () => {
  it.effect('is none the first time, checked behind the list, then kept: a refusal for a little while, a fetch for longer', () =>
    Effect.gen(function* () {
      let checks = 0
      let fetches = false
      const refused = { projectId: 'p', repository: 'r', fetches: false }
      const kept = keptAccess(
        () =>
          Effect.sync(() => {
            checks += 1
            return [fetches ? { ...refused, fetches: true } : refused]
          }),
        (scan) => scan,
      )
      assert.isUndefined(yield* kept('w', 'p'))
      assert.strictEqual(checks, 1)
      assert.deepStrictEqual(yield* kept('w', 'p'), [refused])
      assert.strictEqual(checks, 1)
      // The person signs it in there: asked again soon after a refusal.
      fetches = true
      yield* TestClock.adjust(REFUSAL_STANDS)
      assert.deepStrictEqual(yield* kept('w', 'p'), [refused])
      assert.strictEqual(checks, 2)
      assert.deepStrictEqual(yield* kept('w', 'p'), [{ ...refused, fetches: true }])
      // One that fetches stands longer.
      yield* TestClock.adjust(REFUSAL_STANDS)
      yield* kept('w', 'p')
      assert.strictEqual(checks, 2)
      yield* TestClock.adjust(ACCESS_STANDS)
      yield* kept('w', 'p')
      assert.strictEqual(checks, 3)
      // Each worker's project apart.
      assert.isUndefined(yield* kept('other', 'p'))
    }),
  )
})
