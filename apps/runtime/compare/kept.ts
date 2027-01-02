import { createHash } from 'node:crypto'
import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { artifactsOf } from './compare'
import type { Busy } from './seeds'

/*
 * What a project's own screens show, written straight into a store that is closed: pins, notes, instructions, a tracker,
 * automations with their runs, canvases with their files and comments, what commands printed, and paired devices. Each in more than one state, so each branch
 * of what reads them is taken; the store's own checks hold every row, and what a row points at is there.
 */

const id = (prefix: string, number: number) => `${prefix}_${number.toString(16).padStart(32, '0')}`
const at = (minute: number) => new Date(Date.UTC(2026, 9, 1, 8, minute)).toISOString()

type Value = string | number | null

export const keepAll = ({ database, projects, tasks, coordinator }: Busy) => {
  const store = new DatabaseSync(database)
  store.exec('BEGIN')
  const put = (table: string, row: Readonly<Record<string, Value>>) => {
    const keys = Object.keys(row)
    store.prepare(`INSERT INTO ${table} (${keys.join(', ')}) VALUES (${keys.map(() => '?').join(', ')})`).run(...Object.values(row))
  }
  const one = (sql: string, ...values: ReadonlyArray<Value>) => Object.values(store.prepare(sql).get(...values) ?? {})[0] as string
  const [first = '', second = ''] = projects
  const [task, other] = tasks
  if (task === undefined || other === undefined) throw new Error('A store at work has two tasks')
  const person = one(`SELECT id FROM actors WHERE kind = 'person'`)
  const agent = one(`SELECT id FROM actors WHERE kind <> 'person'`) ?? person
  const device = one('SELECT device_id FROM connections')
  const threadOf = (taskId: string) => one(`SELECT id FROM threads WHERE task_id = ? AND kind = 'task'`, taskId)

  for (const [index, { taskId }] of [task, other].entries())
    put('pins', { actor_id: person, task_id: taskId, project_id: first, pinned_at: at(index) })

  // Two merged, late one evening and early one morning in UTC, so the day each is counted on is the computer's own.
  const merged = store.prepare(`UPDATE tasks SET state = 'done', settled_at = ? WHERE id = ?`)
  const day = 86_400_000
  const today = Math.floor(Date.now() / day) * day
  for (const [index, { taskId }] of tasks.slice(1, 3).entries())
    merged.run(new Date(today - (index + 2) * day + (index === 0 ? 0.5 : 23.5) * 3_600_000).toISOString(), taskId)
  store.exec(`UPDATE external_links SET state = 'merged' WHERE kind = 'change'`)

  for (const [index, by, dropped] of [
    [1, person, null],
    [2, agent, null],
    [3, person, at(9)],
  ] as const)
    put('project_notes', {
      id: id('note', index),
      project_id: first,
      body: `Note ${index}: “naïve” 😀`,
      created_by_actor_id: by,
      created_at: at(5 - index),
      dropped_at: dropped,
      dropped_by_actor_id: dropped === null ? null : person,
    })

  for (const [scope, scopeId] of [
    ['everywhere', ''],
    ['project', first],
  ] as const)
    put('instructions', {
      scope,
      scope_id: scopeId,
      body: `Say it plainly, ${scope}.\nTwice.`,
      changed_by_actor_id: person,
      changed_at: at(1),
    })

  // The first project's tracker went to another connection of the same account; the second's has none left.
  const tracker = (number: number, state: string, web: string, workspace: string | null) =>
    put('connections', {
      id: id('conn', number),
      device_id: device,
      product: 'linear',
      web_url: web,
      api_url: web,
      account_id: 'me',
      account_login: 'me',
      auth: 'token',
      credential_ref: `ref-${number}`,
      state,
      created_at: at(number),
      updated_at: at(number),
      workspace_key: workspace,
      workspace_name: workspace,
    })
  tracker(1, 'removed', 'https://linear.app/acme', 'acme')
  tracker(2, 'ready', 'https://linear.app/acme', 'acme')
  tracker(3, 'removed', 'https://linear.app/old', null)
  const bind = store.prepare(
    'UPDATE projects SET tracker_connection_id = ?, tracker_container_id = ?, tracker_container_name = ? WHERE id = ?',
  )
  bind.run(id('conn', 1), null, null, first)
  bind.run(id('conn', 3), 'TEAM', 'The team', second)

  const task_ = { kind: 'task', review: null, end: 'ready' }
  const review = { kind: 'review', reviewRequested: true, newPushes: true }
  const parts = {
    allowEverything: false,
    late: 'once',
    lead: { agentId: 'claude-code', model: 'small', effort: null },
    minutes: 45,
    zone: 'Europe/Budapest',
  }
  const schedules: ReadonlyArray<readonly [schedule: object, work: object, state: string]> = [
    [{ every: 'week', days: [1, 3, 5], at: '09:00' }, task_, 'on'],
    [{ every: 'hour', minute: 17 }, task_, 'proposed'],
    [{ every: 'week', days: [7], at: '23:59' }, task_, 'paused'],
    [{ every: 'pullRequestOpened', only: [{ field: 'title', match: 'contains', value: 'fix' }] }, review, 'on'],
    [{ every: 'issueLabeled', label: 'bug' }, task_, 'on'],
    [{ every: 'hour', minute: 3 }, task_, 'deleted'],
    // One this Althar can't read: left out of the list, and refused by itself.
    [{ every: 'fortnight' }, task_, 'on'],
  ]
  for (const [index, [schedule, work, state]] of schedules.entries()) {
    const automation = id('auto', index + 1)
    store.exec('PRAGMA defer_foreign_keys = ON')
    put('automations', {
      id: automation,
      project_id: first,
      device_id: device,
      state,
      paused_by: state === 'paused' ? 'itself' : null,
      pause_reason: state === 'paused' ? 'It failed three times.' : null,
      definition: 1,
      posts_reviews: index % 2,
      // On from far off, so the TypeScript's own clock starts none of them while it is asked.
      since: '2099-01-01T00:00:00.000Z',
      made_by_actor_id: person,
      created_at: at(index),
      updated_at: at(index),
    })
    put('automation_definitions', {
      automation_id: automation,
      project_id: first,
      number: 1,
      name: `Automation ${index}`,
      prompt: 'Look at it',
      parts: JSON.stringify({ ...parts, schedule, work }),
      made_by_actor_id: person,
      made_at: at(index),
    })
  }
  // None still starting: the TypeScript takes one up as it opens, and makes its task.
  const states = ['made', 'nothing', 'failed', 'missed', 'skipped', 'running']
  for (let index = 0; index < 60; index += 1) {
    const state = states[index % states.length] ?? 'made'
    // Two of each slot: the slot itself, and what it found, so a slot with no more to say than its reviews is left out.
    const slot = Math.floor(index / 2)
    put('automation_occurrences', {
      id: id('occ', index),
      project_id: first,
      automation_id: id('auto', (slot % 3) + 1),
      definition: 1,
      cause: index % 5 === 0 ? 'now' : 'schedule',
      slot: `slot-${slot}`,
      subject: index % 2 === 0 ? '' : `#${index}`,
      subject_title: index % 2 === 0 ? null : `Pull request ${index}`,
      state,
      reason: index % 3 === 0 ? 'Because.' : null,
      task_id: state === 'running' || index % 4 === 0 ? (index % 8 === 0 ? other : task).taskId : null,
      due_at: at(index),
      fired_at: at(Math.floor(index / 3)),
      ended_at: state === 'running' ? null : at(index),
    })
  }

  const digest = (number: number) => number.toString(16).padStart(64, '0')
  const artifacts = artifactsOf(database)
  /** Bytes kept as the artifact store keeps them, by their digest. */
  const kept = (bytes: string | Uint8Array) => {
    const sha256 = createHash('sha256').update(bytes).digest('hex')
    mkdirSync(join(artifacts, sha256.slice(0, 2)), { recursive: true })
    writeFileSync(join(artifacts, sha256.slice(0, 2), sha256), bytes)
    return sha256
  }
  const drawn = (bytes: string | Uint8Array, size = bytes.length) => ({
    path: 'index.md',
    sha256: kept(bytes),
    size,
    type: 'text/markdown',
  })
  const marked = Uint8Array.of(0xef, 0xbb, 0xbf, 0x61, 0xe2, 0x82, 0x7a, 0xff, 0xed, 0xa0, 0x80)
  const other_ = { path: 'a.css', sha256: digest(1), size: 1, type: 'text/css' }
  /** What each version drawn keeps: its text, one that is part no text, and each way there is none to read. */
  const manifests = [
    { entry: 'index.md', files: [other_, drawn('# Words\n\nAnd “more”: 🙂\r\n')] },
    { entry: 'index.md', files: [drawn(marked, 11.5)] },
    { entry: 'index.md', files: [drawn('Two of a path'), drawn('the second')], more: 1 },
    { entry: 'index.md', files: [drawn('As much as is drawn', 2 * 1024 * 1024)] },
    { entry: 'index.md', files: [drawn('More than is drawn', 2 * 1024 * 1024 + 1)] },
    { entry: 'index.md', files: [other_] },
    { entry: 'index.md', files: [{ ...drawn('No bytes'), sha256: digest(1) }] },
    { entry: 'index.md', files: [{ ...drawn('No type'), type: undefined }] },
    { files: [drawn('No entry')] },
    { entry: 'index.md', files: [drawn('One wrong beside it'), { path: 'b' }] },
  ].map((manifest) => kept(JSON.stringify(manifest)))
  manifests.push(kept('{"entry":'), kept('null'), digest(1), kept('7'), kept('{"entry":"x","entry":"index.md","files":[],"files":null}'))
  let drawing = 0
  const repository = one('SELECT id FROM repository_bindings WHERE project_id = ?', first)
  const said = one('SELECT id FROM user_inputs')
  for (const [index, versions] of [14, 1, 2, 0].entries()) {
    const canvas = id('cnv', index + 1)
    put('canvases', {
      id: canvas,
      project_id: first,
      name: `canvas-${index}`,
      title: `Canvas ${index}`,
      kind: 'markdown',
      group_name: index === 1 ? 'designs' : null,
      created_by_actor_id: person,
      created_at: at(index),
      archived_at: index === 2 ? at(50) : null,
    })
    for (let number = 1; number <= versions; number += 1) {
      const by = number === 2 ? null : task.taskId
      put('canvas_versions', {
        canvas_id: canvas,
        number,
        base: number === 1 ? null : number - 1,
        manifest: index === 0 ? (manifests[drawing++] ?? '') : (manifests[number + 12] ?? ''),
        entry: 'index.md',
        // One opens with bytes kept here, the others with none.
        entry_sha256: number === 2 ? kept(marked) : digest(number + 9),
        kind: 'markdown',
        title: `Version ${number}`,
        note: number === 1 ? null : 'Changed it',
        files: number,
        bytes: number * 1000,
        actor_id: agent,
        thread_id: by === null ? coordinator : threadOf(by),
        task_id: by,
        created_at: at(number * 3 + index),
      })
    }
  }
  const [canvas, saved] = [id('cnv', 1), id('cnv', 2)]
  put('canvas_seen', { canvas_id: canvas, version: 2, seen_at: at(20) })
  const anchors = [
    { kind: 'whole' },
    { kind: 'passage', text: 'words', heading: null },
    { kind: 'area', x: 0.1, y: 0.25, width: 1, height: 0.333333333 },
    { kind: 'element', selector: 'p > a', label: 'a', text: 'Go', page: 'one' },
  ]
  for (const [index, anchor] of anchors.entries()) {
    const comment = id('ccm', index + 1)
    put('canvas_comments', {
      id: comment,
      canvas_id: canvas,
      version: 1,
      anchor: JSON.stringify(anchor),
      body: `Comment ${index}`,
      author_actor_id: person,
      user_input_id: said,
      thread_id: coordinator,
      position: index + 1,
      created_at: at(30),
    })
    for (let sequence = 1; sequence <= index; sequence += 1)
      put('canvas_resolutions', {
        comment_id: comment,
        sequence,
        resolved: sequence % 2,
        by_version: sequence === 1 ? null : 3,
        note: sequence === 1 ? 'Done' : null,
        actor_id: agent,
        created_at: at(30 + sequence),
      })
  }
  const published = {
    repositoryId: repository,
    path: 'docs',
    how: 'pr',
    version: 1,
    commit: 'abc',
    pullRequest: { number: 7, url: 'https://x' },
  }
  for (const [one_, last, how] of [
    [canvas, published, 'pr'],
    [saved, null, 'main'],
  ] as const)
    put('canvas_saves', {
      canvas_id: one_,
      repository_id: repository,
      path: 'docs/design',
      how,
      follow: how === 'pr' ? 1 : 0,
      tracking: '{}',
      request: '{}',
      next_version: 1,
      through_version: 1,
      published: last === null ? null : JSON.stringify(last),
      state: last === null ? 'failed' : 'saved',
      problem: last === null ? 'No way to push.' : null,
    })

  // What commands printed, whole, cut short, partly no text, and kept nowhere or under what is no digest.
  const outputs = [
    { sha256: kept('done\n'), dropped: 0 },
    { sha256: kept(marked), dropped: 12_345 },
    { sha256: kept(''), dropped: 0.5 },
    { sha256: kept('Said, not run') },
    { sha256: kept('No count') },
    { sha256: digest(1), dropped: 0 },
    { sha256: 'no digest', dropped: 0 },
    { sha256: 7, dropped: 0 },
    { sha256: null },
    null,
  ]
  const session = one('SELECT id FROM provider_sessions LIMIT 1')
  const top = Number(one('SELECT max(sequence) FROM thread_items WHERE thread_id = ?', coordinator))
  for (const [index, output] of outputs.entries())
    put('thread_items', {
      id: id('item', index),
      project_id: first,
      thread_id: coordinator,
      sequence: top + index + 1,
      kind: index === 3 ? 'agent_message' : 'tool_call',
      tool_call_id: index === 3 ? null : `kept-${index}`,
      provider_session_id: session,
      content: JSON.stringify({ title: 'Ran it', output }),
      created_at: at(index),
    })

  for (let index = 1; index <= 5; index += 1) {
    const paired = id('dev', index)
    put('devices', { id: paired, name: `Phone ${index}`, created_at: at(index) })
    put('client_devices', {
      device_id: paired,
      actor_id: person,
      public_key: `${index}`.repeat(42) + 'A',
      role: index === 4 ? 'socket' : 'paired_device',
      revision: index,
      created_at: at(index),
      revoked_at: index === 2 ? at(40) : null,
    })
  }
  store.exec('COMMIT')
  store.close()
  return {
    automations: schedules.map((_, index) => id('auto', index + 1)),
    canvases: [1, 2, 3, 4].map((number) => id('cnv', number)),
    outputs: outputs.map((_, index) => id('item', index)),
    devices: [1, 2, 3, 4, 5].map((number) => id('dev', number)),
  }
}
