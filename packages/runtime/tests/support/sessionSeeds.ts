import { execFileSync } from 'node:child_process'
import { chmodSync, mkdirSync, rmSync, symlinkSync, truncateSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

import type { ActorId, DeviceId, RuntimeInstanceId, WorkspaceId } from '@althar/domain'

import type { InstanceInfo } from '../../src/store/instance/instance'
import { at, COORDINATOR, DEVICE, idOf, PERSON, placed, PROJECT, row, SESSION, SYSTEM, TASK, THREAD } from './storeVectors'

/*
 * The rows and the repositories the vectors of what a session is told are about (apps/runtime/crates/sessions/tests): each
 * maker gives a row with what its table needs, and the case says what differs.
 */

/** The coordinator, by its actor; the lead of the base task's; the vectors' other task and its thread. */
export const COORDINATOR_ACTOR = idOf('act', 3)
export const LEAD_ACTOR = idOf('act', 4)
export const OTHER_TASK = idOf('task', 2)
export const OTHER_THREAD = idOf('thr', 3)

export const INSTANCE: InstanceInfo = {
  workspaceId: idOf('ws', 1) as WorkspaceId,
  id: idOf('rti', 1) as RuntimeInstanceId,
  deviceId: DEVICE as DeviceId,
  personId: PERSON as ActorId,
  systemId: SYSTEM as ActorId,
  coordinatorId: COORDINATOR_ACTOR as ActorId,
  afterCrash: false,
}

type Columns = Readonly<Record<string, string | number | null>>

/** A maker of a table's rows, each numbered. */
const maker =
  (table: string, prefix: string, columns: (n: number) => Columns) =>
  (n: number, more: Columns = {}) =>
    row(table, { id: idOf(prefix, n), project_id: PROJECT, ...columns(n), ...more })

const json = (value: unknown) => JSON.stringify(value)

export const taskRow = maker('tasks', 'task', (n) => ({
  title: `Task ${n}`,
  slug: `task-${n}`,
  state: 'open',
  created_by_actor_id: PERSON,
  created_at: at(n - 50),
}))

export const threadRow = maker('threads', 'thr', (n) => ({ kind: 'task', created_at: at(n - 50) }))

export const inputRow = maker('user_inputs', 'input', (n) => ({
  thread_id: THREAD,
  sequence: n,
  command_id: idOf('cmd', n),
  disposition: 'after_current',
  body: `Words ${n}`,
  author_actor_id: PERSON,
  state: 'delivered',
  accepted_at: at(n - 30),
  sender_kind: 'window',
}))

export const turnRow = maker('turn_deliveries', 'turn', (n) => ({
  thread_id: THREAD,
  provider_session_id: SESSION,
  controller_generation: 1,
  state: 'completed',
  requested_at: at(n * 10 - 60),
}))

export const attentionRow = maker('attention_requests', 'attn', (n) => ({
  task_id: TASK,
  kind: 'question',
  payload: '{}',
  state: 'open',
  created_at: at(n - 30),
}))

export const decisionRow = maker('decisions', 'dec', (n) => ({
  outcome: 'answer',
  decided_by_actor_id: PERSON,
  decided_at: at(n - 20),
  sender_kind: 'window',
}))

export const bindingRow = maker('repository_bindings', 'repo', (n) => ({
  slug: `repository-${n}`,
  role: 'primary',
  display_name: `repository-${n}`,
  created_at: at(n - 60),
}))

export const locationRow = maker('repository_locations', 'loc', (n) => ({
  binding_id: idOf('repo', n),
  device_id: DEVICE,
  kind: 'existing',
  path: `$FOLDER/checkouts/${n}`,
  state: 'ready',
  created_at: at(n - 60),
}))

export const folderRow = maker('folders', 'ws', (n) => ({
  task_id: TASK,
  binding_id: idOf('repo', n),
  device_id: DEVICE,
  access: 'write',
  path: `$FOLDER/app`,
  base_ref: 'main',
  branch: 'althar/fix-the-total',
  state: 'ready',
  created_at: at(n - 40),
}))

export const planRow = maker('task_plans', 'plan', (n) => ({
  task_id: TASK,
  workflow_version_id: idOf('wver', 1),
  proposed_by_actor_id: COORDINATOR_ACTOR,
  state: 'accepted',
  proposed_at: at(n - 45),
  decided_at: at(n - 44),
}))

export const runRow = maker('runs', 'run', (n) => ({
  task_id: TASK,
  workflow_version_id: idOf('wver', 1),
  policy_id: idOf('pol', 1),
  state: 'running',
  created_at: at(n - 40),
}))

/** A run's step under way: its execution, its node and the attempt at it. */
export const stepRows = (n: number, key: string, attempt: Columns = {}): ReadonlyArray<string> => [
  row('workflow_executions', {
    id: idOf('wexe', n),
    project_id: PROJECT,
    run_id: idOf('run', n),
    workflow_version_id: idOf('wver', 1),
    state: 'running',
    created_at: at(n - 40),
  }),
  row('nodes', {
    id: idOf('node', n),
    project_id: PROJECT,
    execution_id: idOf('wexe', n),
    node_key: key,
    type: 'agent',
    added_in_revision: 1,
    state: 'running',
    created_at: at(n - 40),
  }),
  row('node_attempts', {
    id: idOf('natt', n),
    project_id: PROJECT,
    node_id: idOf('node', n),
    attempt_number: 1,
    run_attempt_id: idOf('ratt', 1),
    controller_generation: 1,
    state: 'running',
    admitted_at: at(n - 39),
    ...attempt,
  }),
]

export const linkRow = maker('external_links', 'xlink', (n) => ({
  task_id: TASK,
  product: 'github',
  kind: 'change',
  external_id: `x${n}`,
  ref: `${n}`,
  key: `#${n}`,
  url: `https://github.com/acme/app/pull/${n}`,
  created_at: at(n - 30),
  updated_at: at(n - 30),
}))

export const changeRow = maker('repository_changes', 'rchg', (n) => ({
  change_set_id: idOf('cset', n),
  binding_id: idOf('repo', 1),
  folder_id: idOf('ws', 1),
  branch: 'althar/fix-the-total',
  created_at: at(n - 30),
  updated_at: at(n - 30),
}))

export const noteRow = maker('project_notes', 'note', (n) => ({ body: `Note ${n}`, created_by_actor_id: PERSON, created_at: at(n - 30) }))

export const helperRow = maker('helpers', 'helper', (n) => ({
  task_id: TASK,
  thread_id: idOf('thr', 20 + n),
  folder_id: idOf('ws', 1),
  name: `Helper ${n}`,
  brief: 'Look at the tests.',
  agent_id: 'codex',
  state: 'working',
  started_at: at(n - 20),
}))

export const policyRow = (n: number, rules: unknown) =>
  row('policies', {
    id: idOf('pol', n),
    project_id: PROJECT,
    revision: n,
    rules: json(rules),
    created_by_actor_id: SYSTEM,
    created_at: at(-30),
  })

export const instructionRow = (scope: 'project' | 'everywhere', body: string) =>
  row('instructions', {
    scope,
    scope_id: scope === 'project' ? PROJECT : '',
    body,
    changed_by_actor_id: PERSON,
    changed_at: at(-30),
  })

/** An errand with a step for each of `steps`, waiting. */
export const errandRows = (n: number, errand: Columns, steps: ReadonlyArray<Columns>): ReadonlyArray<string> => [
  row('errands', {
    id: idOf('errand', n),
    project_id: PROJECT,
    thread_id: COORDINATOR,
    message_id: idOf('input', n),
    words: `Words of errand ${n}`,
    state: 'open',
    created_at: at(n - 30),
    news_at: at(n - 30),
    ...errand,
  }),
  ...steps.map((step, index) =>
    row('errand_steps', {
      errand_id: idOf('errand', n),
      project_id: PROJECT,
      step_key: `step-${index + 1}`,
      position: index + 1,
      tool: 'push_tag',
      target: 'v1.0.0',
      request: '{}',
      waits: '[]',
      state: 'waiting',
      ...step,
    }),
  ),
]

/** Events in the ledger's order, each `[aggregate, id, type, payload, actor]`. */
export const eventRows = (
  events: ReadonlyArray<readonly [aggregate: string, id: string, type: string, payload?: unknown, actor?: string]>,
  from = 1,
): ReadonlyArray<string> =>
  events.map(([aggregate, id, type, payload = {}, actor = PERSON], index) =>
    row('record_events', {
      sequence: from + index,
      id: idOf('evt', from + index),
      project_id: PROJECT,
      aggregate_type: aggregate,
      aggregate_id: id,
      aggregate_revision: from + index,
      type,
      payload: json(payload),
      actor_id: actor,
      occurred_at: at(from + index - 30),
    }),
  )

/** The coordinator's and the lead's actors, beside the base's. */
export const ACTORS: ReadonlyArray<string> = [
  row('actors', { id: COORDINATOR_ACTOR, kind: 'agent', agent_id: 'codex', display_name: 'Coordinator', created_at: at(-60) }),
  row('actors', { id: LEAD_ACTOR, kind: 'agent', agent_id: 'codex', display_name: 'Lead', created_at: at(-60) }),
]

/** A step that makes a repository: `git …`, `write path words`, `sized path bytes`, `link path to` or `remove path`. */
export type Made = ReadonlyArray<string>

/** Who commits, and when, so a commit is the same wherever it is made. */
const COMMITS = {
  GIT_AUTHOR_NAME: 'Someone',
  GIT_AUTHOR_EMAIL: 'someone@example.com',
  GIT_AUTHOR_DATE: '2026-11-01T09:00:00Z',
  GIT_COMMITTER_NAME: 'Someone',
  GIT_COMMITTER_EMAIL: 'someone@example.com',
  GIT_COMMITTER_DATE: '2026-11-01T09:00:00Z',
  GIT_CONFIG_GLOBAL: '/dev/null',
  GIT_CONFIG_NOSYSTEM: '1',
}

/** Makes a repository by its steps (apps/runtime/crates/sessions/tests/common/repositories.rs). */
export const makeRepository = (folder: string, steps: ReadonlyArray<Made>) => {
  mkdirSync(folder, { recursive: true })
  for (const [does, ...given] of steps) {
    if (does === 'git') {
      execFileSync('git', given, { cwd: folder, env: { ...process.env, ...COMMITS }, stdio: 'pipe' })
      continue
    }
    const [path = '', words = ''] = given
    const file = join(folder, path)
    if (does === 'remove') {
      rmSync(file, { recursive: true })
      continue
    }
    mkdirSync(dirname(file), { recursive: true })
    if (does === 'link') {
      symlinkSync(placed(words, dirname(folder)), file)
      continue
    }
    writeFileSync(file, does === 'sized' ? '' : placed(words))
    if (does === 'sized') truncateSync(file, Number(words))
    chmodSync(file, 0o644)
  }
}

/** A commit of files, whole. */
export const committed = (message: string, files: Readonly<Record<string, string>>): ReadonlyArray<Made> => [
  ...Object.entries(files).map(([path, words]) => ['write', path, words]),
  ['git', 'add', '-A'],
  ['git', 'commit', '-q', '-m', message],
]

/** A repository with its first commit, on main. */
export const STARTED: ReadonlyArray<Made> = [
  ['git', 'init', '-q', '-b', 'main'],
  ...committed('Start', { 'README.md': 'Words\n', 'src/total.ts': 'export const total = 1\n' }),
]

/** That first commit. */
export const FIRST_COMMIT = 'de57701dca0195956d5b299e83d7a541d4b68739'
