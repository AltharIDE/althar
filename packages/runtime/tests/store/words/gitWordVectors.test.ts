import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'

import { GitFailed } from '../../../src/kit/errors/errors'
import { words } from '../../../src/store/words/words'
import { seeded } from '../../kit/git/vectors/hostile'

/*
 * What the window is told of a git command that failed, kept for the Rust to say the same
 * (apps/runtime/crates/api/src/git_words.rs): git's own line, or how it ended, and all it said for Details.
 */

const { below, pick, text } = seeded(20_261_231)

const SAID = [
  'fatal: ',
  'error: ',
  'not a git repository (or any of the parent directories): .git',
  "Unable to create '/w/web/.git/index.lock': File exists.",
  'could not read Username for ',
  'https://me:secret-in-a-url@host.test/a.git',
  'Could not read from remote repository.',
  'usage: git switch',
  'hint: try again',
  '\n',
  '\n\n',
  '!',
  '…',
  '.',
]
const ARGS = [['status'], ['-c', 'core.hooksPath=/dev/null', 'worktree', 'add'], ['--no-optional-locks', 'diff'], ['-c'], []]

describe('a git failure’s words held for the Rust', () => {
  const kept = vectors(new URL('../../../../../apps/runtime/crates/api/tests/vectors/gitWords.json', import.meta.url))
  afterAll(() => kept.kept())

  it('says each failure', () => {
    for (let at = 0; at < 300; at++) {
      const input = {
        args: pick(ARGS),
        cwd: '/w/a web',
        stderr: below(3) === 0 ? pick(['', '  \n']) : text(SAID, 8),
        ...(below(3) === 0 ? { reason: pick(['It printed too much', 'spawn EACCES.', '']) } : {}),
        ...pick([
          {},
          { code: 128 },
          { code: 1 },
          { code: 128, signal: 'SIGKILL' },
          { timedOut: true, timeout: pick([400, 1_000, 1_499, 15_000, 60_000, 90_000, 120_000]) },
        ]),
        ...(below(12) === 0 ? { gone: true } : {}),
      }
      const { message, detail = null } = words(new GitFailed(input), (id) => id)
      kept.vector(`failure ${at + 1}`, input, [message, detail])
    }
  })
})
