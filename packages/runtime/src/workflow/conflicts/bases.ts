import type { CodeHost, Repository } from '@althar/connectors'
import { Clock, Effect } from 'effect'

import { forkOf } from '../../kit/git/forks'
import type { GitFailed } from '../../kit/errors/errors'
import { fetchedInto, namedRemotes } from '../../kit/git/git'

/*
 * The branches pull requests go into, fetched to look for conflicts with them: a branch at most every few turns, which the
 * worktrees of a repository share, and a remote that couldn't be reached not tried again for each of them.
 */

/** Where the branch a fork's pull request goes into is fetched, where none of its clone's remotes has its parent. */
const PARENT_FETCHED = 'refs/althar/parent/'

/** What git says where a remote answers, but hasn't the branch. */
const NO_BRANCH = /couldn['’]t find remote ref/i

/** When a look began, and how many fetches had by then. */
export interface Began {
  readonly at: number
  readonly nth: number
}

/** How a look for conflicts is made. */
export interface HowLooked {
  /** The person's Resolve now: past the rules, a stop and a round handed back. */
  readonly force: boolean
  /** What it goes into is fetched again, however lately it was. */
  readonly fresh: boolean
  /** Made by the sweep, which doesn't ask the host. */
  readonly sweep?: boolean
  /**
   * Where the look, or the turn or sweep it is part of, began (`begins`): what was fetched, or couldn't be, since stands for
   * it, and so does what was fetched lately then, however long it waits for its task.
   */
  readonly began: Began
  /** When its host answered, where it was asked: what was fetched since is as new as what the host said. */
  readonly answered?: Began
}

export const makeBases = (every: number) => {
  /* Where each branch was when last fetched, and when, by its repository's binding and the ref. */
  const fetched = new Map<string, { readonly at: number; readonly nth: number; readonly tip: string }>()
  /* The remotes that couldn't be reached, by their URL: not tried again for what a look, turn or sweep has still to look at. */
  const unreached = new Map<string, { readonly nth: number; readonly failed: GitFailed }>()
  /* How many fetches began: which came since a look did is told by it, not by a clock that may not have moved. */
  let fetches = 0
  /* How many had begun when a branch last moved, as Althar saw: what one of those brings is from before it moved, so it isn't kept. */
  let before = 0
  /* The repository of each pull request listened to, by its link, as its host last had it. */
  const repositories = new Map<string, Repository>()

  /**
   * Where the branch a pull request goes into is fetched to. Into the repository a fork came from, it is that remote's, by
   * whatever name the clone has it; otherwise origin's, as `git fetch` names them. A parent among none of the clone's remotes
   * has its branch fetched beside them, never into origin's, which is the fork's.
   */
  const refOf = (path: string, repository: Repository, target: string) =>
    namedRemotes(path).pipe(
      Effect.map((remotes) => forkOf(remotes)),
      Effect.orElseSucceed(() => null),
      Effect.map((fork) => {
        const its = fork !== null && repository.path.join('/').toLowerCase() === fork.upstream.path.join('/').toLowerCase()
        const remote = its ? fork.upstream.remote : 'origin'
        return remote === null ? `${PARENT_FETCHED}${target}` : `${remote}/${target}`
      }),
    )

  /** Where that branch is, where it needn't be fetched again: fetched since the look began, or lately where not `fresh`. */
  const known = (folder: { readonly binding: string }, ref: string, how: { readonly fresh: boolean; readonly began: Began }) => {
    const one = fetched.get(`${folder.binding}:${ref}`)
    return one !== undefined && (one.nth > how.began.nth || (!how.fresh && how.began.at - one.at < every)) ? one.tip : null
  }

  /**
   * Where that branch is, fetched where it was a while ago, or not since the look began where `fresh`. Where it couldn't be
   * fetched, git's failure, which its caller puts in words.
   */
  const tipOf = (
    folder: { readonly path: string; readonly binding: string },
    host: CodeHost,
    repository: Repository,
    into: { readonly branch: string; readonly ref: string },
    how: { readonly fresh: boolean; readonly began: Began },
  ) =>
    Effect.gen(function* () {
      const at = yield* Clock.currentTimeMillis
      const key = `${folder.binding}:${into.ref}`
      const has = known(folder, into.ref, how)
      if (has !== null) return has
      const target = yield* host.pushTarget(repository)
      const couldnt = unreached.get(target.url)
      if (couldnt !== undefined && couldnt.nth > how.began.nth) return yield* couldnt.failed
      const nth = ++fetches
      const tip = yield* fetchedInto(
        folder.path,
        target,
        into.branch,
        into.ref.startsWith('refs/') ? into.ref : `refs/remotes/${into.ref}`,
      ).pipe(
        Effect.tapError((failed) =>
          Effect.sync(() => {
            if (nth > before && !NO_BRANCH.test(failed.stderr)) unreached.set(target.url, { nth, failed })
          }),
        ),
      )
      unreached.delete(target.url)
      // Of two at once, the later one's stands, whichever ended first.
      if (nth > before && nth > (fetched.get(key)?.nth ?? 0)) fetched.set(key, { at, nth, tip })
      return tip
    })

  return {
    known,
    refOf,
    tipOf,
    /** Where a look, or a turn or sweep of them, begins. */
    begins: Effect.map(Clock.currentTimeMillis, (at): Began => ({ at, nth: fetches })),
    /** One moved, as Althar saw: each is fetched again, one whose fetch is under way too. */
    moved: () => {
      before = fetches
      fetched.clear()
      unreached.clear()
    },
    repositories,
  }
}

export type Bases = ReturnType<typeof makeBases>
