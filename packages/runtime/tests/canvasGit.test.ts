import { assert, describe, it } from 'vitest'

import { gitSaid, problemIn } from '../src/canvasGit'
import { GitFailed } from '../src/errors'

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
    assert.strictEqual(gitSaid('warning: something\nhint: try again\n'), 'warning: something')
    const long = gitSaid(`fatal: ${'x'.repeat(400)}`)
    assert.lengthOf(long ?? '', 160)
    assert.isTrue(long?.endsWith('…'))
    assert.isNull(gitSaid('\nhint: only a hint\n'))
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
