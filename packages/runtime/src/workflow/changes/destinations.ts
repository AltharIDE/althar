import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Instance } from '../../store/instance/instance'
import { contentOf } from '../../store/threads/itemContent'
import { inBranchOrItsRemote } from '../../kit/git/git'
import type { Snapshot } from './changeRecords'

/*
 * Where a task's pull requests are to go. A change stacked on another goes
 * into that one's branch until that one's pull request merges: merged into
 * it after, or once it was closed, its work goes nowhere. So Merge refuses
 * one its host still has going there, and a task isn't done by one that did.
 */

interface Destination {
  /** The branch its work is to go into: what the task works toward, else its repository's default branch. */
  readonly into: string
  readonly defaultBranch: string
  /** Whether that is one the task works toward by name. Where it isn't, one the person pointed elsewhere on its host may go there. */
  readonly named: boolean
  /** Whether it is its change's last pull request: one after it takes what it left. */
  readonly last: boolean
  /** The repository's own folder, where this device has it. */
  readonly root: string | null
  /** The pull requests the task's other changes in the repository have had, by their branches. */
  readonly others: ReadonlyArray<{ readonly branch: string; readonly url: string; readonly toward: string | null }>
}

/** Where the task's pull request at `url` is to go; null for one that is of no change of the task's. */
export const destinationOf = (taskId: string, url: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    const [own] = yield* sql<{
      id: string
      bindingId: string
      toward: string | null
      base: string | null
      root: string | null
      last: string
    }>`
      SELECT w.id, w.binding_id, w.toward, coalesce(b.default_base_ref, w.base_ref) AS base,
        (SELECT r.path FROM repository_locations r WHERE r.binding_id = b.id AND r.device_id = ${instance.deviceId}) AS root,
        (SELECT pull_request_url FROM repository_changes WHERE folder_id = w.id AND pull_request_url IS NOT NULL
          ORDER BY created_at DESC, rowid DESC LIMIT 1) AS last
      FROM repository_changes c JOIN folders w ON w.id = c.folder_id JOIN repository_bindings b ON b.id = w.binding_id
      WHERE c.pull_request_url = ${url} AND w.task_id = ${taskId} ORDER BY c.created_at DESC, c.rowid DESC LIMIT 1`
    if (own === undefined) return null
    const others = yield* sql<{ branch: string; url: string; toward: string | null }>`
      SELECT c.branch, c.pull_request_url AS url, w.toward FROM repository_changes c JOIN folders w ON w.id = c.folder_id
      WHERE w.task_id = ${taskId} AND w.binding_id = ${own.bindingId} AND w.id <> ${own.id} AND w.reviewing IS NULL
        AND c.pull_request_url IS NOT NULL ORDER BY c.created_at DESC, c.rowid DESC`
    // What it is stacked on has had its pull request: it goes where that one goes, from the first that has a place of its own.
    let toward = own.toward
    const passed = new Set<string>()
    for (;;) {
      const below = others.find((one) => one.branch === toward)
      if (below === undefined) break
      toward = passed.has(below.branch) ? null : below.toward
      passed.add(below.branch)
    }
    const defaultBranch = (own.base ?? '').replace(/^origin\//, '')
    const destination: Destination = {
      into: toward ?? defaultBranch,
      defaultBranch,
      named: toward !== null,
      last: own.last === url,
      root: own.root,
      others,
    }
    return destination
  })

/** Whether merging into `target` would leave its work out of where it is to go. */
export const strays = (to: Destination, target: string): boolean =>
  to.others.some((one) => one.branch === target) || (to.named && target !== to.into)

/** Whether Althar heard of one of a task's pull requests merging before another did. */
const mergedBefore = (taskId: string, first: string, then: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const arrivals = yield* sql<{ content: string }>`
      SELECT i.content FROM thread_items i JOIN threads t ON t.id = i.thread_id
      WHERE t.task_id = ${taskId} AND t.kind = 'task' AND i.kind = 'arrival' ORDER BY i.sequence`
    const merged = arrivals.map((row) => contentOf('arrival', row.content)).filter((arrival) => arrival?.kind === 'merged')
    const at = (url: string) => merged.findIndex((arrival) => arrival?.url === url)
    return at(first) !== -1 && at(first) < at(then)
  })

/**
 * Where a merged pull request's work is to go, where it isn't there: it merged into another change's branch that had merged
 * already, or never did, or into a branch the task doesn't work toward. Null where it is there, gone with the one it was
 * merged into or by git's word, and where it went into the repository's default branch or a pull request since takes it.
 */
export const strayedFrom = (
  taskId: string,
  merged: Snapshot,
  seen: ReadonlyArray<Snapshot>,
): Effect.Effect<string | null, Effect.Error<ReturnType<typeof destinationOf>>, SqlClient.SqlClient | Instance> =>
  Effect.gen(function* () {
    let at = merged
    const passed = new Set<string>()
    for (;;) {
      const to = yield* destinationOf(taskId, at.url)
      if (to === null || !to.last || at.target === undefined || at.target === to.defaultBranch || !strays(to, at.target)) return null
      passed.add(at.url)
      const below = to.others.flatMap((one) =>
        one.branch === at.target ? seen.filter((other) => other.url === one.url && other.state === 'merged') : [],
      )[0]
      if (below !== undefined && !passed.has(below.url) && (yield* mergedBefore(taskId, at.url, below.url))) {
        at = below
        continue
      }
      const head = merged.headSha ?? ''
      const landed = to.root !== null && head !== '' && (yield* inBranchOrItsRemote(to.root, head, to.into))
      return landed ? null : to.into
    }
  })
