import { assert, describe, it } from 'vitest'

import { gitSaid, problemIn } from '../../../src/coordinator/canvases/canvasGit'
import { GitFailed } from '../../../src/kit/errors/errors'

const failed = (stderr: string, more: Partial<{ timedOut: boolean; reason: string }> = {}) =>
  new GitFailed({ args: ['fetch'], cwd: '/tmp', stderr, ...more })

describe('a save failure Althar doesn’t know', () => {
  it('says what git said, in a line', () => {
    assert.strictEqual(
      problemIn('althar-brand', 'main', 'fetch', failed("fatal: couldn't find remote ref refs/heads/main\n")),
      "Couldn’t fetch from althar-brand. Git said: “couldn't find remote ref refs/heads/main”.",
    )
  })

  it('takes git’s error over its hints and remarks, and cuts a long one short', () => {
    assert.strictEqual(gitSaid('remote: Enumerating objects\nerror: object file is empty.\nhint: run git fsck\n'), 'object file is empty')
    assert.strictEqual(gitSaid('remote: something went wrong\nhint: try again\n'), 'something went wrong')
    const long = gitSaid(`fatal: ${'x'.repeat(400)}`)
    assert.lengthOf(long, 240)
    assert.isTrue(long.endsWith('…'))
    assert.strictEqual(gitSaid('\nhint: only a hint\n'), '')
  })

  it('never says a credential git echoed, keeping its reason', () => {
    const problem = problemIn(
      'althar-brand',
      'main',
      'fetch',
      failed(
        "fatal: unable to access 'https://x-access-token:ghs_abcdefghijklmnopqrstuvwxyz0123@github.com/a/b.git/': Could not resolve host: github.com\n",
      ),
    )
    assert.include(problem, 'Could not resolve host: github.com')
    assert.match(problem, /https:\/\/\[redacted\]@github\.com\/a\/b\.git\//i)
    assert.notInclude(problem, 'ghs_')
    assert.notInclude(problem, 'x-access-token')
    const query = problemIn(
      'althar-brand',
      'main',
      'fetch',
      failed(
        "fatal: unable to access 'https://git.example.com/a/b.git/?access_token=plainvalue1&signature=plainsig2&x=1': The requested URL returned error: 500\n",
      ),
    )
    assert.include(query, 'The requested URL returned error: 500')
    assert.include(query, 'git.example.com/a/b.git/')
    assert.notInclude(query, 'plainvalue1')
    assert.notInclude(query, 'plainsig2')
    const header = problemIn(
      'althar-brand',
      'main',
      'fetch',
      failed('', { reason: 'spawn failed: Authorization: Bearer abcdefgh12345678' }),
    )
    assert.notInclude(header, 'abcdefgh12345678')
  })

  it('says git took too long where it did, and keeps the plain line where git said nothing', () => {
    assert.include(problemIn('althar-brand', 'main', 'fetch', failed('', { timedOut: true })), 'git took too long')
    assert.strictEqual(
      problemIn('althar-brand', 'main', 'push', failed('')),
      'Couldn’t push to althar-brand. Check that the repository is reachable and you can write to it, then try again.',
    )
  })

  it('still says a known case its own way', () => {
    assert.strictEqual(
      problemIn('althar-brand', 'main', 'fetch', failed('fatal: Authentication failed for https://github.com/a/b.git')),
      'Couldn’t fetch from althar-brand. Check your git sign-in and try again.',
    )
  })
})
