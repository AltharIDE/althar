import type { NewServer } from '@althar/contracts'
import { agentServers, agentVersion, type SignInStatus, SYNCED_AGENTS } from '@althar/provider-adapters'
import { Effect, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { syncIo } from '../../agents/tools/agentTools'
import { Busy } from '../../workflow/busy/busy'
import { Agents, RuntimeConfig } from '../../store/instance/config'
import { Installs } from '../../agents/installs/installs'
import { Launches } from '../../workspace/launches/launches'
import { newServerOf } from '../../coordinator/tools/mcpAdd'
import { Sessions } from '../../sessions/sessions'
import { SignIns } from '../../agents/accounts/signIns'
import { listSkills } from '../../agents/tools/skills'
import { Terminals } from '../../workspace/launches/terminals'

/*
 * What a host reads of the runtime for itself, rather than a window (host.ts):
 * what Quit would stop, what a report needs, and how much the store holds.
 * Counts, ids, versions and states, and names only for the host to hide:
 * never what anyone wrote, and never who an agent is signed in as. And the
 * person's own MCP servers and skills here, which the desktop's main process
 * adds to a workspace a window is on without handing the window their settings.
 */

/**
 * What Quit would stop (DEV-118): the leads and reviewers at work, as Busy
 * counts them (in a step or a turn, or starting one, not only waiting for a
 * place), the project runs still going, what agents left running in the
 * background, and the terminals running something in front of their shell
 * (an idle shell holds nothing to lose). The coordinator and the permission
 * judge are not counted: they hold no work of a task's to lose.
 */
export interface AtWork {
  readonly leads: number
  readonly reviews: number
  readonly runs: number
  readonly left: number
  readonly terminals: number
}

export const atWork = Effect.gen(function* () {
  const busy = yield* Busy
  const sessions = yield* Sessions
  const launches = yield* Launches
  // A task kept at work only by what its agents left running is counted below, as what they left running.
  const holders = (yield* busy.now).holders.filter((holder) => !holder.kept)
  const reviews = holders.filter((holder) => holder.review === true).length
  const leads = holders.length - reviews
  let left = 0
  for (const session of yield* sessions.onTasks) {
    if (!session.background) continue
    const running = yield* sessions.running(session.threadId)
    left += Option.match(running, {
      onNone: () => 0,
      onSome: (found) => found.background.filter((thing) => thing.ended === null).length,
    })
  }
  const runs = (yield* launches.processes()).length
  const terminals = yield* (yield* Terminals).busy
  return { leads, reviews, runs, left, terminals } satisfies AtWork
})

/** How much the store holds, for the host's log as it starts. */
export const storeSize = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const [size] = yield* sql<{
    projects: number
    tasks: number
    threads: number
  }>`SELECT (SELECT count(*) FROM projects) AS projects, (SELECT count(*) FROM tasks) AS tasks, (SELECT count(*) FROM threads) AS threads`
  return size
})

/**
 * The names a report may carry, for the host to hide (DEV-61): the projects'
 * names and slugs, and the rows that name repositories, their folders and
 * remotes. The store is the runtime's alone while it runs, so the host can't
 * read them itself.
 */
export const storeNames = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  // The person's projects first, so each keeps its stand-in however many places for chats with no project there are.
  const projects = yield* sql<{ name: string; slug: string }>`SELECT name, slug FROM projects ORDER BY kind = 'computer'`
  const bindings = yield* sql<{ slug: string; displayName: string; remoteFingerprints: string }>`
    SELECT slug, display_name, remote_fingerprints FROM repository_bindings`
  const locations = yield* sql<{ path: string; observedRemotes: string }>`SELECT path, observed_remotes FROM repository_locations`
  const folders = yield* sql<{ path: string }>`SELECT path FROM project_folders`
  return { projects, bindings, locations, folders }
})

/** An agent as a report has it: its CLI's version, as it says it, and whether any of its accounts is signed in. */
export interface AgentFact {
  readonly id: string
  readonly name: string
  readonly version: string | null
  readonly signIn: SignInStatus | 'not_installed'
}

/* Each CLI's version, asked once a launch: it starts the CLI. */
const versions = new Map<string, string | null>()

/**
 * What a report needs of the runtime (DEV-61): each agent's version and
 * whether it is signed in; the profile's migrations; the thread the report is
 * about, by its task and project; and the latest turns that ended with an
 * error, and the task's own, by their ids.
 */
export const reportFacts = (threadId: string | null) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const agents = yield* Agents
    const installs = yield* Installs
    const signIns = yield* SignIns

    const agentFacts = yield* Effect.forEach(
      agents.list,
      ({ definition }) =>
        Effect.gen(function* () {
          const install = yield* installs.state(definition)
          const installed = definition.cli === undefined || install.located !== null
          if (!versions.has(definition.id) && installed) versions.set(definition.id, yield* agentVersion(definition))
          return {
            id: definition.id,
            name: definition.name,
            version: versions.get(definition.id) ?? null,
            signIn: installed ? yield* signIns.of(definition.id) : 'not_installed',
          } satisfies AgentFact
        }),
      { concurrency: 'unbounded' },
    )

    const migrations = yield* sql<{
      id: number
      name: string
    }>`SELECT migration_id AS id, name FROM schema_migrations ORDER BY migration_id`

    const [thread] =
      threadId === null
        ? []
        : yield* sql<{ taskId: string | null; projectId: string }>`SELECT task_id, project_id FROM threads WHERE id = ${threadId}`
    const taskId = thread?.taskId ?? null
    const turns = yield* sql<{
      id: string
      threadId: string
      taskId: string | null
      agent: string
      state: string
      errorClass: string | null
      endedAt: string | null
    }>`SELECT td.id, td.thread_id, t.task_id, ps.agent_id AS agent, td.state, td.error_class, td.ended_at
      FROM turn_deliveries td
      JOIN provider_sessions ps ON ps.id = td.provider_session_id
      JOIN threads t ON t.id = td.thread_id
      WHERE td.id IN (
        SELECT id FROM turn_deliveries WHERE state = 'failed' ORDER BY requested_at DESC LIMIT 10
      ) OR (${taskId} IS NOT NULL AND t.task_id = ${taskId} AND td.id IN (
        SELECT d.id FROM turn_deliveries d JOIN threads h ON h.id = d.thread_id WHERE h.task_id = ${taskId} ORDER BY d.requested_at DESC LIMIT 15
      ))
      ORDER BY td.requested_at DESC`

    return {
      agents: agentFacts,
      migrations,
      thread: thread === undefined ? null : { taskId: thread.taskId, projectId: thread.projectId },
      turns,
    }
  })

/**
 * The person's own servers here, each once by its name as the first of their agents keeps it, in the shape a server is
 * added in: what a window on another computer's workspace offers to add there, so a task on it has what one here has. One
 * the person turned off isn't offered, nor one over SSE, which a server is never added as.
 */
export const ownServers = Effect.gen(function* () {
  const io = yield* syncIo
  if (io === undefined) return []
  const found = new Map<string, NewServer>()
  for (const agent of SYNCED_AGENTS)
    for (const spec of agentServers(agent, io.home).servers)
      if (!found.has(spec.name) && spec.off !== true && spec.transport !== 'sse') found.set(spec.name, newServerOf(spec))
  return [...found.values()]
})

/** A skill the person added here from GitHub: by its name, where it came from, the commit they approved, and its files' hash then. */
export interface OwnSkill {
  readonly name: string
  readonly repo: string
  readonly subpath: string
  readonly sha: string
  readonly treeHash: string
}

/**
 * The skills the person added here from GitHub and keeps on, each by its name, where it came from, the commit they
 * approved and the hash of its files then: what a window on another computer's workspace offers to add there, as it was. None where this runtime keeps
 * no store or can't read it; one whose files can't be read isn't offered.
 */
export const ownSkills = Effect.gen(function* () {
  const config = yield* RuntimeConfig
  if (config.skills === undefined) return []
  const { skills } = yield* listSkills(config.skills).pipe(Effect.orElseSucceed(() => ({ enabled: true, skills: [] })))
  // One added from where it can be fetched again is the one with where it came from and its commit.
  return skills.flatMap((skill): ReadonlyArray<OwnSkill> =>
    skill.active && !('problem' in skill) && skill.repo !== null && skill.subpath !== null && skill.sha !== null
      ? [{ name: skill.id, repo: skill.repo, subpath: skill.subpath, sha: skill.sha, treeHash: skill.treeHash }]
      : [],
  )
})
