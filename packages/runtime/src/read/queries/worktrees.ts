import { HOSTED, newPullRequestLink } from '@althar/connectors'
import type { ChangeSummary } from '@althar/contracts'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'
import type { ChangeTarget } from '@althar/domain'

import { noteLook, noteUnsure, there, unnoted } from '../../kit/git/standsOn'
import { Changes } from '../../workflow/changes/changes'
import { Connections } from '../../connections/connections'
import { changedBetween, type ChangedFile, changedFiles, fileDiff } from '../../workspace/worktrees/diffs'
import { evidencePaths } from '../../store/artifacts/evidence'
import { GitFailed, NotFound } from '../../kit/errors/errors'
import { KEPT } from '../../workspace/worktrees/bringBack'
import { commitsAhead, commitsOf, git, gitOutcome, IN_TARGET, indexStamp, namedRemotes, PUSHED, branchRemoteIn } from '../../kit/git/git'
import { madeOnto, sameWorkOn } from '../../kit/git/sameContent'
import { reachedRemote } from '../../kit/git/sshHosts'
import { toolCallMoves } from '../../store/tools/toolMoves'
import type { InstanceInfo } from '../../store/instance/instance'

/** How many keepers there are: each one's facts are told apart by its number. */
let keepers = 0

/** A worktree on this device, and the task it is for: what is kept of it goes when its task leaves the screens. */
interface Owner {
  readonly path: string
  readonly taskId: string
  readonly projectId: string
}

/**
 * One kind of fact about worktrees, by path, kept with what it follows from
 * (its key): the same key, the same fact, without asking git; another, and it
 * is worked out again. A failure isn't kept.
 */
const keeper = <A>(owners: Map<string, Owner>) => {
  const kept = new Map<string, { readonly key: string; readonly value: A; readonly time: number }>()
  const which = (keepers += 1)
  let times = 0
  /*
   * Which time a path's fact was worked out: a card kept from it (kit/git/standsOn.ts) holds while it is the same one, and not
   * once it is worked out again, as a person looking reads it afresh, or let go of. Its key is noted by what it follows from.
   */
  const timeOf = (path: string) => String(kept.get(path)?.time ?? '')
  const noted = (path: string, value: A) =>
    Effect.as(noteLook({ key: `kept ${which} ${path}`, again: () => Promise.resolve(timeOf(path)), said: timeOf(path) }), value)
  return {
    /** What is kept for `key`, else `work`, kept; `fresh` does the work whatever is kept, and keeps it. */
    of: <E>(owner: Owner, key: string, work: Effect.Effect<A, E>, fresh = false): Effect.Effect<A, E> =>
      Effect.suspend(() => {
        // A folder a later task reuses isn't taken for the earlier one's.
        const whole = `${owner.taskId} ${key}`
        const found = kept.get(owner.path)
        if (!fresh && found !== undefined && found.key === whole) return noted(owner.path, found.value)
        // Its answer stands on its key, whoever asks git for it; where git can't tell, what is made of that isn't kept.
        return unnoted(work).pipe(
          Effect.tapCause(() => noteUnsure('git failed')),
          Effect.tap((value) =>
            Effect.sync(() => {
              owners.set(owner.path, owner)
              times += 1
              kept.set(owner.path, { key: whole, value, time: times })
            }),
          ),
          Effect.flatMap((value) => noted(owner.path, value)),
        )
      }),
    drop: (path: string) => kept.delete(path),
  }
}

/*
 * What git said of each worktree on this device, kept while it looks the
 * same, so a screen read again starts one git process a worktree rather
 * than a dozen. A look is the commits of its head and of the refs it is
 * read against, from one `cat-file`, and its index file's stamp. What
 * follows from commits alone is kept by those commits, so it is never
 * stale: where the branch meets its default branch and how many commits
 * it has since, whether it is in its default branch, how many commits
 * its pull request doesn't have. The files a task changed also hold what
 * isn't committed: they are kept while the head, the index and the
 * lead's tool calls are as they were. A file changed by hand, or by
 * something left running, and not staged shows at the next commit,
 * stage or tool call of the lead's, or when the person looks at the
 * task's changes: its screen reads them fresh as it opens, and as its
 * outputs or changes are shown (`fresh`). Nothing that acts goes
 * by what is kept: merging and pushing check again, in git, that the
 * head the person saw is still the branch's.
 */
export const worktreeFacts = (instance: InstanceInfo) => {
  const owners = new Map<string, Owner>()
  /** Where a worktree's branch meets its default branch, and how many commits it has since: by its start, its head and the default branch's. */
  const forksKept = keeper<{ readonly base: string; readonly commits: number }>(owners)
  /** The files a task changed in a worktree: by where they are counted from, its head, its index and the lead's tool calls. */
  const filesKept = keeper<ReadonlyArray<ChangedFile>>(owners)
  /** Where a worktree's head landed: in its default branch here, only in its remote's, or neither (`landedIn`): by the commits. */
  const mergedKept = keeper<'here' | 'there' | null>(owners)
  /** How a worktree's head stands against its pull request's (`againstPullRequest`): by the commits it follows from. */
  const unpushedKept = keeper<{
    readonly localHead: string
    readonly unpushed: number
    readonly diverged: ChangeSummary['diverged']
  }>(owners)

  /** Lets go of what is kept of the worktrees of tasks `gone` says the screens no longer show. */
  const forget = (gone: (owner: Owner) => boolean) => {
    for (const owner of owners.values())
      if (gone(owner)) {
        owners.delete(owner.path)
        for (const facts of [forksKept, filesKept, mergedKept, unpushedKept]) facts.drop(owner.path)
      }
  }

  /** A task's worktrees on this device, one per repository it changes, the project's first first: each with its repository's root here, and whether it has a pull request. */
  const worktreesOf = (taskId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      return yield* sql<{
        slug: string
        name: string
        defaultBranch: string
        path: string
        branch: string
        baseRef: string | null
        baseCommit: string | null
        branched: number
        root: string | null
        opened: number
        taskId: string
        projectId: string
        workspaceId: string
        state: string
        changeTarget: ChangeTarget | null
      }>`
        SELECT b.slug, b.display_name AS name, coalesce(w.toward, b.default_base_ref, w.base_ref) AS default_branch, b.change_target, w.path, w.branch, w.base_ref, w.base_commit,
          w.branched_at IS NOT NULL AS branched, l.path AS root, w.task_id, w.project_id, w.id AS workspace_id, w.state,
          EXISTS (SELECT 1 FROM repository_changes c WHERE c.workspace_id = w.id AND c.pull_request_url IS NOT NULL) AS opened
        FROM workspaces w JOIN repository_bindings b ON b.id = w.binding_id
        LEFT JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ${instance.deviceId}
        WHERE w.task_id = ${taskId} AND w.device_id = ${instance.deviceId} AND w.access = 'write' ORDER BY b.created_at, b.rowid`
    })

  const nothingChanged = { files: [], commits: 0 } as const satisfies {
    readonly files: ReadonlyArray<ChangedFile>
    readonly commits: number
  }

  /** A failure of git's that says nothing, so what failed isn't kept. */
  const unclear = (cwd: string, args: ReadonlyArray<string>, code: number) =>
    Effect.fail(new GitFailed({ args: [...args], cwd, stderr: `exit ${code}` }))

  /**
   * Where a task's change starts, as `baseOf` has it: where its head meets
   * its default branch, or where its worktree started when they never
   * meet, or the default branch isn't known here. Where it started after
   * they meet, as a branch for its next pull request starts from the
   * default branch as its host has it, newer than here (ADR-034), from
   * there.
   */
  const forkOf = (cwd: string, head: string, base: string | null, started: string) => {
    if (base === null) return Effect.succeed(started)
    const args = ['merge-base', base, head]
    return Effect.flatMap(gitOutcome(cwd, ...args), ({ code, stdout }) => {
      if (code === 1) return Effect.succeed(started)
      if (code !== 0) return unclear(cwd, args, code)
      if (stdout === started) return Effect.succeed(stdout)
      return Effect.gen(function* () {
        const [before, on] = yield* Effect.all([
          gitOutcome(cwd, 'merge-base', '--is-ancestor', stdout, started),
          gitOutcome(cwd, 'merge-base', '--is-ancestor', started, head),
        ])
        if (before.code !== 0) return stdout
        if (on.code === 0) return started
        // Started on a squash-merge's commit, its head still on the history that commit replaced: counted from the commit
        // there that holds what it started from, so only what came after shows, as its pull request has it.
        const same = yield* sameWorkOn(cwd, started, head, [base])
        return same?.from ?? stdout
      })
    })
  }

  /** What a task changed in one worktree, committed or not, and in how many commits, from where its change starts; nothing, where git can't tell. */
  const changedIn = (
    owner: Owner,
    look: { readonly head: string; readonly base: string | null; readonly index: string },
    started: string,
    calls: string,
    fresh: boolean,
  ) =>
    Effect.gen(function* () {
      const fork = yield* forksKept.of(
        owner,
        `${started} ${look.base} ${look.head}`,
        Effect.gen(function* () {
          const base = yield* forkOf(owner.path, look.head, look.base, started)
          return { base, commits: yield* commitsAhead(owner.path, base, look.head) }
        }),
      )
      const files = yield* filesKept.of(
        owner,
        `${fork.base} ${look.head} ${look.index} ${calls}`,
        changedFiles(owner.path, fork.base),
        fresh,
      )
      return { files, commits: fork.commits }
    }).pipe(Effect.orElseSucceed(() => nothingChanged))

  /** Whether a commit is in a branch's history; failing, so it isn't kept, where git can't tell. */
  const inHistory = (cwd: string, commit: string, tip: string) => {
    const args = ['merge-base', '--is-ancestor', commit, tip]
    return Effect.flatMap(gitOutcome(cwd, ...args), ({ code }) =>
      code === 0 || code === 1 ? Effect.succeed(code === 0) : unclear(cwd, args, code),
    )
  }

  /**
   * Where a head landed: in its default branch here; only in that branch as its remote has it (`theirs`, as last fetched),
   * as when it merged on its host and this Mac hasn't pulled; or in neither, still to merge. As T3 Code and Orca tell a
   * worktree merged, by the remote's default branch.
   */
  const landedIn = (root: string, head: string, tip: string, theirs: string | null) =>
    Effect.gen(function* () {
      if (yield* inHistory(root, head, tip)) return 'here' as const
      return theirs !== null && theirs !== tip && (yield* inHistory(root, head, theirs)) ? ('there' as const) : null
    })

  /** The branch a default branch follows on its remote (origin/main), and how many commits the remote doesn't have; none without one. */
  const aheadOf = (root: string, branch: string) =>
    Effect.gen(function* () {
      const followed = yield* gitOutcome(root, 'for-each-ref', '--format=%(upstream:short)', `refs/heads/${branch}`)
      const remote = followed.code === 0 && followed.stdout !== '' ? followed.stdout : null
      if (remote === null) return { remote, ahead: 0 }
      const counted = yield* gitOutcome(root, 'rev-list', '--count', `${remote}..refs/heads/${branch}`)
      return { remote, ahead: counted.code === 0 ? Number(counted.stdout) || 0 : 0 }
    })

  /**
   * Where a task's branch stands on its repository's remote, for pushing
   * it without a connection: the remote it goes to, whether that has the
   * branch, how many commits of it it doesn't have, and the host's page
   * for a new pull request from it. None without a remote. What it has
   * is what it said when last asked at this commit (`askRemotes`); not
   * asked, only what git or Althar's own push noted here, which can miss
   * a push made elsewhere: so then a count above none isn't known.
   */
  const branchRemoteOf = (
    root: string,
    worktree: string,
    branch: string,
    base: string,
    head: string,
    baseCommit: string | null,
    target: ChangeTarget | null,
  ) =>
    Effect.gen(function* () {
      const remote = yield* branchRemoteIn(root, base, target)
      if (remote === null) return null
      const asked = (yield* (yield* Changes).askedAt(worktree, branch)) === head
      const [there = null, pushed = null] = yield* commitsOf(root, [
        `refs/remotes/${remote}/${branch}`,
        ...(asked ? [] : [`${PUSHED}${branch}`]),
      ])
      // Its own commits, since it started, on nothing the remote is known to have: what a default branch merged in
      // brought, the remote has already, and the branch where it pushed it, Althar noted.
      const counted =
        head === there || head === pushed
          ? 0
          : yield* gitOutcome(
              worktree,
              'rev-list',
              '--count',
              head,
              '--not',
              ...(baseCommit === null ? [] : [baseCommit]),
              `--remotes=${remote}`,
              ...(pushed === null ? [] : [pushed]),
            ).pipe(Effect.map(({ code, stdout }) => (code === 0 ? Number(stdout) || 0 : null)))
      const ahead = asked || counted === 0 ? counted : null
      // Where the branch goes: the remote's push URL, which can be a fork of the one it fetches from.
      const url = (yield* namedRemotes(root, 'push').pipe(Effect.orElseSucceed(() => []))).find((one) => one.name === remote)?.url
      // The code host Althar knows there, a company's own server it recognised by asking it included, connected or not: its
      // page is laid out as that host's, whatever the server is called.
      const place = url === undefined ? null : yield* (yield* Connections).placeOf(url).pipe(Effect.orElseSucceed(() => null))
      const known = place?.code == null ? HOSTED : new Map([...HOSTED, [place.host, place.code.product]])
      return {
        name: remote,
        branch,
        pushed: there !== null || pushed !== null,
        ahead,
        // An SSH alias of a known host (github.com-work) opens its page on that host.
        newPullRequest:
          url === undefined ? null : newPullRequestLink(yield* reachedRemote(url, (host) => known.has(host)), branch, base, known),
      }
    }).pipe(Effect.orElseSucceed(() => null))

  /**
   * What git says of a task's worktrees, as its screens show it: what it
   * changed, committed or not, and in how many commits, from where it
   * meets its default branch; and its repositories that merge here, for
   * its Merge button: those with no pull request whose branch isn't in
   * their default branch here yet, each with its default branch and its
   * branch's head as it stands. In several repositories, each file is
   * named under its repository's, and the commits are all of theirs.
   * Every worktree is read at the same time, and looked at once. A plain
   * task's worktree with no branch yet has nothing of its own: what its
   * lead writes there is a change once Althar makes its branch.
   */
  const gitOf = (taskId: string, wants: { readonly changed: boolean; readonly here: boolean; readonly fresh?: boolean }) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const worktrees = yield* worktreesOf(taskId)
      // The lead's tool calls, how many and how often one started or changed status (store/tools/toolMoves.ts): how its edits that
      // nobody staged show, once any call starts or ends, however old. Not as a call goes on, which moves its item with every
      // word of its progress and would read git again each time; nor by reading every call's status, thousands in a long one.
      const [counted] = wants.changed
        ? yield* sql<{ threadId: string; count: number }>`
            SELECT t.id AS thread_id, (SELECT count(*) FROM thread_items i WHERE i.thread_id = t.id AND i.kind = 'tool_call') AS count
            FROM threads t WHERE t.task_id = ${taskId} AND t.kind = 'task'`
        : []
      const lead = counted === undefined ? undefined : { calls: `${counted.count}:${toolCallMoves(counted.threadId)}` }
      // A screenshot the lead handed as evidence, left uncommitted, isn't part of what it changed.
      const pictures = wants.changed ? yield* evidencePaths(taskId) : () => false
      const shown = (worktree: string) => (file: ChangedFile) =>
        !(file.uncommitted && file.status === 'added' && pictures(worktree, file.path))
      const each = yield* Effect.forEach(
        worktrees.filter((worktree) => worktree.branched === 1),
        (worktree) =>
          Effect.gen(function* () {
            const owner = { path: worktree.path, taskId: worktree.taskId, projectId: worktree.projectId }
            const inPlace = yield* there(worktree.path)
            // Its folder removed once it finished, what it changed is read in its repository, from the commit kept as it went (ADR-056).
            if (!inPlace && worktree.state === 'cleaned')
              return { worktree, changed: wants.changed ? yield* removedChanges(worktree) : nothingChanged, here: [], merged: [] }
            const branch = `refs/heads/${worktree.defaultBranch}`
            const [[head = null, base = null, tip = null, started = null, inTarget = null], index] = inPlace
              ? yield* Effect.all(
                  [
                    commitsOf(worktree.path, [
                      'HEAD',
                      worktree.baseRef ?? '',
                      branch,
                      worktree.baseCommit ?? '',
                      `${IN_TARGET}${worktree.branch}`,
                    ]),
                    indexStamp(worktree.path),
                  ],
                  { concurrency: 'unbounded' },
                )
              : [[], '']
            const merges = wants.here && worktree.opened === 0
            // The default branch as its remote has it, as last fetched, where the task started from it (`origin/main`): where a
            // task's work is merged is the remote's to say, not this Mac's copy, which is behind whenever the person hasn't pulled.
            const theirs =
              worktree.baseRef !== null &&
              worktree.baseRef !== worktree.defaultBranch &&
              worktree.baseRef.endsWith(`/${worktree.defaultBranch}`)
                ? base
                : null
            const [changed, landed] = yield* Effect.all(
              [
                wants.changed && head !== null && worktree.baseCommit !== null
                  ? // A head publishing found wholly in the branch it goes into, as its host had it, changed nothing of its own: what
                    // it took in of that branch past its base isn't its change (DEV-328), as Changes.nothingBuilt reads it.
                    changedIn(
                      owner,
                      { head, base: inTarget === head ? head : base, index },
                      worktree.baseCommit,
                      lead?.calls ?? '',
                      wants.fresh === true,
                    )
                  : Effect.succeed(nothingChanged),
                merges && head !== null && tip !== null && worktree.root !== null
                  ? mergedKept
                      .of(owner, `${head} ${tip} ${theirs}`, landedIn(worktree.root, head, tip, theirs))
                      .pipe(Effect.orElseSucceed(() => null))
                  : Effect.succeed(null),
              ],
              { concurrency: 'unbounded' },
            )
            // Merged here, once it holds work of its own: whether its default branch is on its remote yet. Past a base still
            // here: one a history rewrite pruned says nothing of what is its own, and an empty branch moved onto the new
            // history would read as merged (DEV-312) until Ship or publishing finds its base again.
            const mergedHere =
              merges &&
              landed === 'here' &&
              (worktree.baseCommit === null || (started !== null && head !== started)) &&
              worktree.root !== null
            const remote = mergedHere && worktree.root !== null ? yield* aheadOf(worktree.root, worktree.defaultBranch) : null
            return {
              worktree,
              changed,
              // Neither here nor on the remote's: work of its own to merge. One merged on its remote already (a pull request
              // merged there, or nothing of its own past where it started) has nothing to merge here, nor to push.
              here:
                merges && landed === null
                  ? [
                      {
                        repository: worktree.slug,
                        name: worktree.name,
                        branch: worktree.defaultBranch,
                        head,
                        remote:
                          head === null || worktree.root === null
                            ? null
                            : yield* branchRemoteOf(
                                worktree.root,
                                worktree.path,
                                worktree.branch,
                                worktree.defaultBranch,
                                head,
                                worktree.baseCommit,
                                worktree.changeTarget,
                              ),
                      },
                    ]
                  : [],
              merged:
                remote === null ? [] : [{ repository: worktree.slug, name: worktree.name, branch: worktree.defaultBranch, ...remote }],
            }
          }),
        { concurrency: 'unbounded' },
      )
      return {
        files: each.flatMap(({ worktree, changed }) =>
          worktrees.length > 1
            ? changed.files.filter(shown(worktree.path)).map((file) => ({
                ...file,
                path: `${worktree.slug}/${file.path}`,
                from: file.from === null ? null : `${worktree.slug}/${file.from}`,
              }))
            : changed.files.filter(shown(worktree.path)),
        ),
        commits: each.reduce((sum, { changed }) => sum + changed.commits, 0),
        here: each.flatMap(({ here }) => here),
        merged: each.flatMap(({ merged }) => merged),
      }
    })

  /**
   * What a task whose folder was removed changed, read in its repository:
   * from where it met its default branch to the commit kept as its folder
   * went, or its branch; nothing where git can't tell.
   */
  const removedChanges = (worktree: {
    readonly root: string | null
    readonly workspaceId: string
    readonly branch: string
    readonly baseRef: string | null
    readonly baseCommit: string | null
  }) =>
    Effect.gen(function* () {
      if (worktree.root === null || worktree.baseCommit === null) return nothingChanged
      const root = worktree.root
      const [kept = null, branch = null, base = null] = yield* commitsOf(root, [
        `${KEPT}${worktree.workspaceId}`,
        `refs/heads/${worktree.branch}`,
        worktree.baseRef ?? '',
      ])
      const head = kept ?? branch
      if (head === null) return nothingChanged
      const fork = yield* forkOf(root, head, base, worktree.baseCommit)
      return { files: yield* changedBetween(root, fork, head), commits: yield* commitsAhead(root, fork, head) }
    }).pipe(
      // Read as nothing changed, which the window shows until a later read: said, so a failure of git's here isn't hidden (#745).
      Effect.catch((error) =>
        Effect.as(Effect.logWarning('Could not read what a task whose folder was removed changed', error), nothingChanged),
      ),
    )

  /** One file's diff for a task whose folder was removed, read in its repository as `removedChanges` reads its files (ADR-056). */
  const removedDiff = (
    worktree: {
      readonly root: string | null
      readonly workspaceId: string
      readonly branch: string
      readonly baseRef: string | null
      readonly baseCommit: string | null
      readonly state: string
    },
    path: string,
  ) =>
    Effect.gen(function* () {
      if (worktree.state !== 'cleaned' || worktree.root === null || worktree.baseCommit === null)
        return yield* new NotFound({ kind: 'task’s worktree', id: worktree.workspaceId })
      const root = worktree.root
      const [kept = null, branch = null, base = null] = yield* commitsOf(root, [
        `${KEPT}${worktree.workspaceId}`,
        `refs/heads/${worktree.branch}`,
        worktree.baseRef ?? '',
      ])
      const head = kept ?? branch
      if (head === null) return yield* new NotFound({ kind: 'task’s worktree', id: worktree.workspaceId })
      return yield* fileDiff(root, yield* forkOf(root, head, base, worktree.baseCommit), path, head)
    })

  /** How many commits `from` has that none of `not` has; failing, so it isn't kept, where git can't tell. */
  const countOnly = (cwd: string, from: string, not: ReadonlyArray<string>) =>
    Effect.map(git(cwd, 'rev-list', '--count', from, '--not', ...not), Number)

  /**
   * A worktree's head against its pull request: how many commits on it the
   * pull request doesn't have, what is still the person's to push; or,
   * where the branch no longer adds to it, how they parted. The pull
   * request's head is what it was pushed from, else the commit Althar last
   * pushed (`sent`). Where its head isn't under the branch's, but what
   * crediting made it from is, the branch is still on its commits as the
   * lead made them, and counts from there. Otherwise either Althar pushed
   * it and the branch was rewritten since (counted without the default
   * branch's commits, which a rebase brings in), or it came from
   * elsewhere, counted where it is here. A plain push of either would be
   * refused, so neither has anything to push. One look at the commits;
   * what follows from them is kept by them.
   */
  const againstPullRequest = (owner: Owner, pullRequestHead: string | null, sent: string | null, base: string | null) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      // One not known, as an empty revision, is null.
      const [localHead = null, there = null, ours = null, tip = null] = yield* commitsOf(owner.path, [
        'HEAD',
        ...[pullRequestHead, sent, base].map((commit) => commit ?? ''),
      ])
      const none = { localHead, unpushed: 0, diverged: null }
      if (localHead === null) return none
      const from = there ?? ours
      // Its head a commit unknown here, and not what Althar pushed: someone else pushed to it.
      if (pullRequestHead !== null && /^[0-9a-f]{40,64}$/.test(pullRequestHead) && there === null && pullRequestHead !== sent)
        return { localHead, unpushed: 0, diverged: { kind: 'moved' as const, local: 0, onPullRequest: null } }
      if (from === null) return none
      // What crediting made the head from (connections/codeHosts/credit.ts): a push sends the branch's commits made again, and the branch stays on
      // them as the lead made them where it couldn't be moved onto what went, such as mid-merge. A push credits them again.
      const madeFrom = yield* sql<{ original: string }>`
        SELECT original FROM credited_commits WHERE credited = ${from} AND original != credited`.pipe(Effect.orElseSucceed(() => []))
      // Counted up to the head looked at, not HEAD again: the lead may commit in between.
      return yield* unpushedKept
        .of(
          owner,
          `${from} ${ours} ${tip} ${localHead}`,
          Effect.gen(function* () {
            for (const counted of [from, ...madeFrom.map((row) => row.original)])
              if (yield* inHistory(owner.path, counted, localHead))
                return { localHead, unpushed: yield* commitsAhead(owner.path, counted, localHead), diverged: null }
            const others = [tip].filter((commit): commit is string => commit !== null)
            // The same work on another history, as a branch left on what a squash-merge replaced holds it: only what it
            // adds is the person's to push, as a push makes it again on the pull request's head (`Changes.push`).
            const onto = yield* madeOnto(owner.path, from, localHead, others)
            if (onto !== null) return { localHead, unpushed: onto.after.length, diverged: null }
            return {
              localHead,
              unpushed: 0,
              diverged: {
                kind: from === ours ? ('rewritten' as const) : ('moved' as const),
                local: yield* countOnly(owner.path, localHead, [from, ...others]),
                onPullRequest: yield* countOnly(owner.path, from, [localHead, ...others]),
              },
            }
          }),
        )
        .pipe(Effect.orElseSucceed(() => none))
    })

  return { forget, worktreesOf, gitOf, againstPullRequest, removedDiff, forkOf }
}
