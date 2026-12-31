import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { makeFakeService } from '@althar/connectors/testing'
import { assert, describe, it } from '@effect/vitest'
import { afterEach } from 'vitest'
import { Effect } from 'effect'

import { forgetTold, tell } from '../../../src/kit/git/forks'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { HOST, hosted, until } from '../../support/support'
import {
  PASSED,
  ask,
  asked,
  cards,
  conflictsIn,
  connect,
  moveHostMainOn,
  rounds,
  runtimeWith,
  titled,
} from '../../support/conflictsSupport'

/*
 * A conflict the host reports on a pull request from a fork into the
 * repository it came from: the lead merges that repository's default branch,
 * as `upstream` names it in the fork's clone, and Althar pushes the merge to
 * the fork's branch.
 */

describe('a conflict on a pull request from a fork into the repository it came from', () => {
  afterEach(() => forgetTold())

  /**
   * The fork's clone has the repository it came from as `parent`, or as none of its remotes where null; `told`, its host said so
   * as the project's repositories were read, which a remote named anything but `upstream` needs.
   */
  const resolved = (parent: string | null, told: boolean) => {
    // The repository it came from is one of its own, so its main moves on and the fork's doesn't, whatever else fetches that.
    const { working, bare } = hosted(['you', 'api'])
    const fork = mkdtempSync(join(tmpdir(), 'althar-fork-'))
    execFileSync('git', ['clone', '-q', '--bare', '--', bare, fork])
    if (parent !== null) execFileSync('git', ['remote', 'add', parent, `${HOST}/meridian/api.git`], { cwd: working })
    // The fork's tracking ref for its main, as git has it here; null where there is none.
    const originMain = () => {
      try {
        return execFileSync('git', ['rev-parse', '-q', '--verify', 'refs/remotes/origin/main'], { cwd: working }).toString().trim()
      } catch {
        return null
      }
    }
    const tip = () => {
      try {
        return execFileSync('git', ['rev-parse', 'althar/add-a-retry'], { cwd: fork }).toString().trim()
      } catch {
        return null
      }
    }
    // Where the branch it goes into is, as the host has it beside the fork's.
    const target = () => {
      execFileSync('git', ['fetch', '-q', bare, '+main:refs/heads/theirs'], { cwd: fork })
      return 'theirs'
    }
    const github = makeFakeService({
      pushUrl: ([owner]) => (owner === 'you' ? fork : bare),
      headOf: tip,
      conflictsOf: () => (tip() === null ? undefined : conflictsIn(fork, target(), 'althar/add-a-retry')),
      checksFor: () => PASSED,
    })
    github.addRepository(['you', 'api'])
    github.addRepository(['meridian', 'api'])
    if (told) {
      github.forkFrom(['you', 'api'], ['meridian', 'api'])
      tell(`${HOST}/you/api.git`, { path: ['meridian', 'api'] }, Date.now())
    }
    return Effect.gen(function* () {
      yield* connect
      const projects = yield* Projects
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
      const [repository] = yield* projects.repositories(project.projectId)
      yield* projects.setRepository({ projectId: project.projectId, repositoryId: repository?.id ?? '', changeTarget: 'upstream' })
      const projectId = yield* ask(
        working,
        'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit] [lead:resolve]',
        true,
      )
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && all[0]?.change != null)
      assert.strictEqual(ready?.change?.url, 'https://github.com/meridian/api/pull/1')
      const threadId = ready?.threadId ?? ''
      // Upstream's main moves on, conflicting with the task's change.
      const was = originMain()
      moveHostMainOn(working, bare)
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt, and pushed the merge to PR #1.')
      const [note] = yield* asked(threadId)
      assert.include(note, `merge ${parent === null ? 'refs/althar/parent' : parent}/main into it`)
      // The fork's own tracking ref is the fork's: what was fetched from the repository it came from went beside it.
      if (parent === null) assert.strictEqual(originMain(), was)
      assert.strictEqual(execFileSync('git', ['merge-base', '--is-ancestor', target(), 'althar/add-a-retry'], { cwd: fork }).toString(), '')
      const [round] = yield* rounds(ready?.taskId ?? '')
      assert.strictEqual(round?.url, 'https://github.com/meridian/api/pull/1')
    }).pipe(Effect.provide(runtimeWith({ github })))
  }

  it.live('is resolved from upstream’s default branch, and the merge pushed to the fork', () => resolved('upstream', false))

  it.live('is resolved from the default branch of the remote its host says it came from, whatever it is called', () =>
    resolved('base', true),
  )

  it.live('is resolved from that repository’s default branch, fetched beside origin’s, where none of its remotes is it', () =>
    resolved(null, true),
  )
})
