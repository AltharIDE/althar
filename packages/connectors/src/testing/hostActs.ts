import { existsSync, readFileSync } from 'node:fs'

import type { ConnectorFailed } from '../http/errors'
import type { ChangeRequest, CheckState, Verdict } from '../model/model'
import type { FakeGate, FakeReleaseControls } from './fakeReleases'
import type { FakeControls } from './fakeService'

/*
 * What other people do on the fake code host of a runtime in its own process, where the test that says it can't call the
 * fake: a file it adds to, an act a line, as JSON. The fake takes what is new in it before it answers a call, so an act is
 * done once the runtime next asks the host anything, in the order written. The Rust's fake takes the same lines
 * (apps/runtime/crates/connectors/src/testing/acts.rs).
 */

type On = { readonly number: number }
type By = { readonly bot?: boolean; readonly member?: boolean }

/** A check, as an act gives it. */
export interface ActedCheck {
  readonly name: string
  readonly state: CheckState
  readonly log?: string
  readonly url?: string
}

/** One thing someone does on the host. */
export type HostAct =
  | ({ readonly act: 'open' } & Parameters<FakeControls['addPullRequest']>[0])
  | ({ readonly act: 'comment'; readonly author: string; readonly body: string; readonly path?: string; readonly line?: number } & On & By)
  | ({ readonly act: 'review'; readonly author: string; readonly verdict: Verdict; readonly body?: string } & On & By)
  | ({ readonly act: 'checks'; readonly checks: ReadonlyArray<ActedCheck> } & On)
  /** How a commit's checks stand, whoever's commit it is. */
  | { readonly act: 'checksAt'; readonly sha: string; readonly state: 'passed' | 'failed' | 'running' }
  | ({ readonly act: 'conflict'; readonly yes: boolean } & On)
  /** Its target branch moves on, so its branch is behind; in `conflicts`, both changed the same. */
  | ({ readonly act: 'behind'; readonly conflicts?: ReadonlyArray<string> } & On)
  | ({ readonly act: 'push'; readonly head?: string } & On)
  | ({ readonly act: 'merge' | 'close' | 'reopen' | 'ready' | 'draft' | 'enqueue' } & On)
  | ({ readonly act: 'dequeue'; readonly why: NonNullable<ChangeRequest['leftQueue']> } & On)
  /** Its clock is at this time from now on: it goes by itself, not by the scenario's, a second at each thing that happens. */
  | { readonly act: 'clock'; readonly at: string }
  /** An issue opened in a repository, by its ref, `owner/repo#1`: the account's where `assigned`. */
  | {
      readonly act: 'issue'
      readonly ref: string
      readonly title: string
      readonly labels?: ReadonlyArray<string>
      readonly assigned?: boolean
    }
  /** A repository there was forked from another, there too, which the account can push to or not. */
  | { readonly act: 'fork'; readonly path: ReadonlyArray<string>; readonly of: ReadonlyArray<string>; readonly canPush: boolean }
  /** Its target branches merge through a queue from now on. */
  | { readonly act: 'queues' }
  /** They require these checks from now on. */
  | { readonly act: 'requires'; readonly checks: ReadonlyArray<string> }
  /** A branch's head moves, as a push or a merge moves it. */
  | { readonly act: 'moveBranch'; readonly path: ReadonlyArray<string>; readonly branch: string; readonly commit: string }
  /** Someone else tags a commit. */
  | { readonly act: 'tag'; readonly path: ReadonlyArray<string>; readonly name: string; readonly commit: string }
  /** CI starts a run on a branch or a tag, waiting on its gates, else running, unless `state` says; its id is the next, from 1. */
  | {
      readonly act: 'startRun'
      readonly path: ReadonlyArray<string>
      readonly ref: string
      readonly name?: string
      readonly state?: CheckState
      readonly gates?: ReadonlyArray<FakeGate>
    }
  | { readonly act: 'finishRun'; readonly id: string; readonly state: CheckState }
  /** CI drafts a tag's release, whose id is the next too. */
  | { readonly act: 'draftRelease'; readonly path: ReadonlyArray<string>; readonly tag: string; readonly files?: ReadonlyArray<string> }
  /** Calls to `method` wait, as a slow host's do, until `letGo`. */
  | { readonly act: 'hold'; readonly method: string }
  | { readonly act: 'letGo' }
  /** The next call to `method` fails. */
  | {
      readonly act: 'fail'
      readonly method: string
      readonly reason: ConnectorFailed['reason']
      readonly retryAt?: string
      readonly status?: number
      readonly message?: string
      readonly after?: number
    }

type Acted = FakeControls & FakeReleaseControls

/** Does one on the fake. */
const done = (host: Acted, one: HostAct): void => {
  switch (one.act) {
    case 'open':
      return void host.addPullRequest(one)
    case 'comment':
      return void host.commentAs(one.number, one.author, one.body, one)
    case 'review':
      return void host.reviewAs(one.number, one.author, one.verdict, one.body, one)
    case 'checks':
      return host.setChecks(one.number, one.checks)
    case 'checksAt':
      return host.checksAt(one.sha, one.state)
    case 'conflict':
      return host.conflict(one.number, one.yes)
    case 'behind':
      return host.fallBehind(one.number, one.conflicts)
    case 'push':
      return void host.pushTo(one.number, one.head)
    case 'merge':
      return host.mergeByHand(one.number)
    case 'close':
      return host.close(one.number)
    case 'reopen':
      return host.reopen(one.number)
    case 'ready':
      return host.readyByHand(one.number)
    case 'draft':
      return host.draftByHand(one.number)
    case 'enqueue':
      return host.enqueueByHand(one.number)
    case 'dequeue':
      return host.dequeue(one.number, one.why)
    case 'clock':
      return host.clockAt(one.at)
    case 'issue':
      return void host.addIssue({ ref: one.ref, title: one.title, assigned: one.assigned ?? false, with: { labels: one.labels ?? [] } })
    case 'fork':
      host.addRepository(one.of)
      host.letPush(one.of, one.canPush)
      return host.forkFrom(one.path, one.of)
    case 'queues':
      return host.mergeQueue()
    case 'requires':
      return host.requires(one.checks)
    case 'moveBranch':
      return host.moveBranch(one.path, one.branch, one.commit)
    case 'tag':
      return host.tagByHand(one.path, one.name, one.commit)
    case 'startRun':
      return void host.startRun(one.path, one)
    case 'finishRun':
      return host.finishRun(one.id, one.state)
    case 'draftRelease':
      return void host.draftRelease(one.path, one.tag, one.files)
    case 'hold':
      return host.hold(one.method)
    case 'letGo':
      return host.letGo()
    case 'fail':
      return host.failNext(one.method, one.reason, one.retryAt, one.status, {
        ...(one.message === undefined ? {} : { message: one.message }),
        ...(one.after === undefined ? {} : { after: one.after }),
      })
  }
}

/** Does on the fake what the file at `path` says and hasn't been done, each time it is run. */
export const actsFrom = (path: string, host: () => Acted): (() => void) => {
  let taken = 0
  return () => {
    if (!existsSync(path)) return
    const lines = readFileSync(path, 'utf8').split('\n').slice(0, -1)
    for (const line of lines.slice(taken)) {
      taken += 1
      done(host(), JSON.parse(line) as HostAct)
    }
  }
}
