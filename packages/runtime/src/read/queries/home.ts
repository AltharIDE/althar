import { join } from 'node:path'

import { NEW_PROJECT_DEFAULTS, type HomeEvent, type HomeSnapshot, type ProjectList, waitingIn } from '@althar/contracts'
import { Clock, Deferred, Effect, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { parse, text } from '../../connections/codeHosts/changeSnapshot'
import { Sessions } from '../../sessions/sessions'
import type { Queries } from './queries'
import { callRows, callsIn } from './calls'
import type { Cards } from './cards'
import { itemOf } from './items'
import type { QueriesKit } from './kit'

/** A call that waits on the person, as what counts and says what waits reads it. */
export interface WaitingCall {
  readonly id: string
  readonly kind: string
  readonly payload: unknown
  readonly createdAt: string
  readonly projectId: string
  readonly taskId: string | null
  readonly threadId: string
  /** Its task's title; a coordinator's question, its project's name. */
  readonly title: string
}

/** What waits on the person: each task the home shows, as its card stands, and the calls. */
export interface Waiting {
  readonly tasks: HomeSnapshot['tasks']
  readonly calls: ReadonlyArray<WaitingCall>
}

/** How far back the home reads what the loop did, before the person has ever left it here. */
const FIRST_LOOK = 24 * 60 * 60 * 1000
/** The most of what the loop did the home reads. */
const EVENTS = 50

/** The home, every project and what waits on the person across them: what the home, the edge, the Dock's badge and the notifications read. */
export const homeReads = (
  { run, onReaders, sharing, instance, config, reader, cursor, readAt, live, forget, standing, primed }: QueriesKit,
  { homeTasks }: Cards,
) => {
  /**
   * The agents at work now, as Althar's own state of them says (Sessions), which the store's rows don't: each session in a
   * turn, which the store then keeps, by its thread's task, only while its turn can go on (not waiting on the person's answer to a
   * question or a permission it asked in it); and the tasks whose next turn waits for its account's usage limit to reset.
   * A session gone, or one between turns waiting on the person, is none.
   */
  const agentsAtWork = Effect.gen(function* () {
    const sessions = yield* Sessions
    const turning: Array<string> = []
    const resetting = new Set<string>()
    for (const session of yield* sessions.onTasks) {
      if (session.turnRunning) turning.push(session.sessionId)
      else if (Option.exists(yield* sessions.running(session.threadId), (running) => running.usageOut !== undefined))
        resetting.add(session.taskId)
    }
    return { turning: JSON.stringify(turning), resetting: JSON.stringify([...resetting]) }
  })

  /**
   * Every project not archived, newest first: its work, its rules for accounts, and how much waits on the person in it.
   * Or only `only`, as the feed sends a project that moved (objects.ts). This computer's place for chats with no project is
   * none of the person's projects, so it isn't one of them (`computerPlace`).
   */
  const projectsOf = (only: string | null) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const at = yield* cursor
      const { turning, resetting } = yield* agentsAtWork
      const rows = yield* sql<
        Omit<ProjectList['projects'][number], 'rotateAccounts' | 'onlyAccounts' | 'repositories' | 'worktrees' | 'yours'> & {
          readonly rotateAccounts: number
          readonly onlyAccounts: string | null
          readonly repositories: string
        }
      >`
      SELECT p.id, p.name, p.slug, p.ink,
        (SELECT max(at) FROM (SELECT created_at AS at FROM tasks WHERE project_id = p.id
          UNION ALL SELECT settled_at FROM tasks WHERE project_id = p.id AND settled_at IS NOT NULL)) AS last_work_at,
        coalesce(
          (SELECT f.path FROM project_folders f WHERE f.project_id = p.id AND f.device_id = ${instance.deviceId}),
          (SELECT l.path FROM repository_bindings b JOIN repository_locations l ON l.binding_id = b.id
            WHERE b.project_id = p.id AND l.device_id = ${instance.deviceId} ORDER BY b.created_at, b.rowid LIMIT 1)
        ) AS repository,
        (SELECT json_group_array(name) FROM (SELECT b.display_name AS name FROM repository_bindings b
          WHERE b.project_id = p.id AND b.detached_at IS NULL ORDER BY b.created_at, b.rowid)) AS repositories,
        (SELECT count(*) FROM tasks t WHERE t.project_id = p.id) AS tasks,
        (SELECT count(*) FROM provider_sessions s WHERE s.project_id = p.id AND s.state IN (${sql.unsafe(live)})) AS running,
        -- Its tasks at work: one of its agents in a turn that isn't waiting on the person's answer, or waiting for its
        -- account's usage to reset (agentsAtWork), or a step of its latest run held for a usage limit. Never a run that only
        -- says it runs: an idle chat or lead waiting on the person, or a session that died or never answered, has no agent at work.
        (SELECT count(*) FROM tasks k
          WHERE k.project_id = p.id AND k.state NOT IN ('done', 'abandoned')
            AND (k.id IN (SELECT h.task_id FROM provider_sessions s JOIN threads h ON h.id = s.thread_id
                WHERE s.id IN (SELECT value FROM json_each(${turning})) AND s.state <> 'waiting_approval')
              OR k.id IN (SELECT value FROM json_each(${resetting}))
              OR EXISTS (SELECT 1 FROM runs r JOIN workflow_executions e ON e.run_id = r.id JOIN nodes n ON n.execution_id = e.id
                JOIN node_attempts a ON a.node_id = n.id
                WHERE r.id = (SELECT id FROM runs WHERE task_id = k.id ORDER BY created_at DESC, rowid DESC LIMIT 1) AND r.state = 'running'
                  AND a.state = 'held' AND a.hold_reason = 'usage_limit'))) AS working,
        coalesce((SELECT json_extract(r.rules, '$.usageLimit') FROM policies r WHERE r.project_id = p.id ORDER BY r.revision DESC LIMIT 1), 'move') AS usage_limit,
        coalesce((SELECT json_extract(r.rules, '$.accounts.rotate') FROM policies r WHERE r.project_id = p.id ORDER BY r.revision DESC LIMIT 1), ${NEW_PROJECT_DEFAULTS.rotateAccounts ? 1 : 0}) AS rotate_accounts,
        (SELECT json_extract(r.rules, '$.accounts.only') FROM policies r WHERE r.project_id = p.id ORDER BY r.revision DESC LIMIT 1) AS only_accounts,
        (SELECT t.id FROM threads t WHERE t.project_id = p.id AND t.kind = 'coordinator' AND t.owner_actor_id = ${instance.personId}) AS coordinator_thread_id
      FROM projects p WHERE p.archived_at IS NULL AND p.kind = 'repository' ${only === null ? sql`` : sql`AND p.id = ${only}`}
      ORDER BY p.created_at DESC, p.id DESC`
      // What waits on the person in each, as its board counts it, from the cards the watcher keeps: none is worked out here.
      const { tasks, calls } = yield* waiting
      const yours = waitingIn(tasks, calls)
      return {
        cursor: at,
        projects: rows.map((row) => ({
          ...row,
          yours: yours.get(row.id) ?? 0,
          rotateAccounts: row.rotateAccounts === 1,
          onlyAccounts:
            row.onlyAccounts === null ? null : (JSON.parse(row.onlyAccounts) as Readonly<Record<string, ReadonlyArray<string>>>),
          repositories: JSON.parse(row.repositories) as ReadonlyArray<string>,
          // Where its tasks' worktrees are, once it has had a task (ADR-006).
          worktrees: row.tasks > 0 ? join(config.worktreeRoot, row.slug) : null,
        })),
      }
    })
  const projects = projectsOf(null)

  /** One project as the projects list it, and how many tasks it settled, which its board counts; none where it isn't listed. */
  const projectListed = (projectId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [project] = (yield* projectsOf(projectId)).projects
      if (project === undefined) return undefined
      const [counted] = yield* sql<{
        total: number
      }>`SELECT COUNT(*) AS total FROM tasks WHERE project_id = ${projectId} AND state IN ('done', 'abandoned')`
      return { project, settledTotal: counted?.total ?? 0 }
    })

  /**
   * The home: every project, and across them what waits on the person,
   * what runs, and what the loop did since `since`, or since they last left
   * the home here, or, before they ever did, over the last day.
   */
  const home = (since?: string, deviceId: string = instance.deviceId, cached = false) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const at = yield* cached ? cursor : readAt
      const [device] = yield* sql<{
        looked: string | null
      }>`SELECT home_looked_at AS looked FROM devices WHERE id = ${deviceId}`
      const looked = device?.looked ?? null
      const from = since ?? looked ?? new Date((yield* Clock.currentTimeMillis) - FIRST_LOOK).toISOString()
      const [{ open, tasks }, calls, events, projectList] = yield* Effect.all(
        [homeTasks(cached), callsIn(null), eventsSince(from, cached), projects],
        { concurrency: cached ? 'unbounded' : 1 },
      )
      // What is kept of a task's worktrees goes once it is settled: the home reads every open one.
      forget((owner) => !open.has(owner.taskId))
      return {
        cursor: at,
        looked,
        since: from,
        tasks,
        calls: calls.map((one) => ({ ...one.call, projectId: one.projectId })),
        events,
        projects: projectList.projects,
      } satisfies HomeSnapshot
    })

  /**
   * What the loop did since `from`, newest first, never what the person
   * did: each step's result, each usage limit and quiet step it dealt with,
   * and the permission asks the projects' rules answered, counted.
   */
  const eventsSince = (from: string, cached: boolean) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const readEvents = sql<{
        id: string
        sequence: number
        kind: string
        content: string
        createdAt: string
        projectId: string
        taskId: string
        threadId: string
        slug: string
        title: string
      }>`
        SELECT i.id, i.sequence, i.kind, i.content, i.created_at, i.project_id, k.id AS task_id, t.id AS thread_id, k.slug, k.title
        FROM thread_items i JOIN threads t ON t.id = i.thread_id AND t.kind = 'task' JOIN tasks k ON k.id = t.task_id
        JOIN projects p ON p.id = i.project_id
        WHERE p.archived_at IS NULL AND i.created_at > ${from}
          AND (i.kind = 'step_result' OR (i.kind = 'notice' AND json_extract(i.content, '$.about') = 'stall'))
        ORDER BY i.created_at DESC, i.sequence DESC LIMIT ${EVENTS}`
      const items = yield* cached ? reader.read(readEvents) : readEvents
      const events: Array<HomeEvent> = items.flatMap((row): ReadonlyArray<HomeEvent> => {
        const base = {
          id: row.id,
          at: row.createdAt,
          projectId: row.projectId,
          task: { id: row.taskId, threadId: row.threadId, slug: row.slug, title: row.title },
        }
        const item = itemOf({ ...row, agentId: null, inputState: null, disposition: null, decision: null })
        if (item?.kind === 'step_result') return [{ ...base, kind: 'step', result: item.content }]
        if (item?.kind !== 'notice') return []
        const about = text(JSON.parse(row.content), 'about') === 'stall' ? 'stall' : 'limit'
        return [{ ...base, kind: 'dealt', about, title: item.content.title, description: item.content.description }]
      })
      // Each automatic answer counted under whoever made it, never the person's own answers.
      const answered = yield* sql<{ actorId: string; count: number; first: string }>`
        SELECT d.decided_by_actor_id AS actor_id, count(*) AS count, min(d.decided_at) AS first
        FROM decisions d JOIN projects p ON p.id = d.project_id
        WHERE p.archived_at IS NULL AND d.permission_request_id IS NOT NULL
          AND d.decided_by_actor_id IN (${instance.systemId}, ${instance.coordinatorId}) AND d.decided_at > ${from}
        GROUP BY d.decided_by_actor_id`
      for (const group of answered) {
        const by = group.actorId === instance.coordinatorId ? 'coordinator' : 'rules'
        events.push({ kind: 'answered', id: `answered:${by}:${from}`, by, at: group.first, count: group.count })
      }
      return events
    })

  /** What waits on the person across the projects, as the card watcher last worked each card out (cardWatcher.ts). */
  const waiting = Effect.gen(function* () {
    yield* Deferred.await(primed)
    const sql = yield* SqlClient.SqlClient
    const archived = new Set((yield* sql<{ id: string }>`SELECT id FROM projects WHERE archived_at IS NOT NULL`).map((row) => row.id))
    const calls = yield* callRows(null)
    return {
      tasks: [...standing.values()].filter((task) => !archived.has(task.projectId)),
      calls: calls.map((call): WaitingCall => ({
        id: call.id,
        kind: call.kind,
        payload: parse(call.payload),
        createdAt: call.createdAt,
        projectId: call.projectId,
        taskId: call.taskId,
        threadId: call.threadId,
        title: call.taskTitle ?? call.projectName,
      })),
    } satisfies Waiting
  })
  /** This device's place for the person's chats with no project, by its id: null on a home that keeps none. */
  const computerPlace = Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [place] = yield* sql<{ id: string }>`
      SELECT id FROM projects WHERE kind = 'computer' AND device_id = ${instance.deviceId} AND archived_at IS NULL`
    return place?.id ?? null
  })

  /** The tasks one person pinned in a project, latest first: theirs alone, never the task's. */
  const pins = (actorId: string, projectId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const rows = yield* sql<{ taskId: string }>`
        SELECT task_id FROM pins WHERE actor_id = ${actorId} AND project_id = ${projectId} ORDER BY pinned_at DESC, rowid DESC`
      return rows.map((row) => row.taskId)
    })

  const homes = sharing<Effect.Success<ReturnType<typeof home>>, Effect.Error<ReturnType<typeof home>>>()

  return {
    projects: run(onReaders(projects)),
    projectListed: (projectId: string) => run(onReaders(projectListed(projectId))),
    computerPlace: run(onReaders(computerPlace)),
    pins: (actorId, projectId) => run(onReaders(pins(actorId, projectId))),
    home: (since, deviceId, cached = false) =>
      run(onReaders(homes(`${since ?? ''} ${deviceId ?? ''} ${cached}`, home(since, deviceId, cached)))),
    // Read by Nudges as the feed grows, not by a screen: like the feed, it has nothing new until a write commits.
    waiting: run(waiting),
  } satisfies Partial<Queries['Service']>
}
