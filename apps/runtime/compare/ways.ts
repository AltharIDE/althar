import { asked, at, type Task } from './variedTask'

/*
 * The ways a task may stand that a thread's head says something of, by name: what each writes of a task in its store
 * (varied.ts).
 */

const STEP = { model: null, effort: null, skipped: false }
const LEAD = { key: 'implement', agentId: 'claude_code', ...STEP, model: 'big' }
const REVIEWER = { key: 'review', agentId: 'codex', ...STEP }
const PLAN = { steps: [LEAD, REVIEWER], reason: null }
const DIGEST = 'a'.repeat(64)

const shot = (name: string, more: object = {}) => ({
  sha256: name.padEnd(64, '0').replaceAll(/[^0-9a-f]/g, 'b'),
  caption: name,
  description: null,
  mediaType: 'image/png',
  bytes: 1200,
  width: 640,
  height: 480,
  name: `${name}.png`,
  ...more,
})

const report = (evidence: ReadonlyArray<object>, more: object = {}) => ({
  step: 'implement',
  round: 1,
  summary: 'Did more.',
  verdict: null,
  findings: [],
  evidence,
  unverified: null,
  ...more,
})

/** Each way, by its name. */
export const WAYS: Readonly<Record<string, (task: Task) => void>> = {
  'a pull request merged': (task) => task.change(`json_set(snapshot, '$.state', 'merged', '$.draft', json('false'))`),
  'a pull request closed': (task) => task.change(`json_set(snapshot, '$.state', 'closed')`),
  'a pull request ready, needing approval': (task) =>
    task.change(
      `json_set(snapshot, '$.draft', json('false'), '$.rules', json(?))`,
      JSON.stringify({ needs: [{ kind: 'approvals', state: 'unmet', have: 0, need: 2 }], requiredChecks: ['test'], sha: null, at: at(2) }),
    ),
  'checks that failed, passed and ran again': (task) => {
    const link = task.row(`SELECT id FROM external_links WHERE task_id = ? AND kind = 'change'`, task.id)?.id
    if (typeof link !== 'string') return
    const heard = (kind: string, payload: object, minute: number) =>
      task.put('observations', {
        id: task.name('obs'),
        project_id: task.project(),
        subject_type: 'external_link',
        subject_id: link,
        kind,
        payload: JSON.stringify(payload),
        source: 'poll',
        observed_at: at(minute),
      })
    heard('pushed', { headSha: 'one' }, 1)
    heard('checks', { sha: 'one', outcome: 'failed', failed: 2, passed: 1, total: 3, failing: ['test', 'lint'] }, 2)
    heard('pushed', { headSha: 'two' }, 6)
    heard('checks_running', { sha: 'two' }, 7)
    heard('review', { sha: 'two', author: 'someone', verdict: 'changes_requested' }, 8)
    heard('checks', { sha: 'two', outcome: 'passed', failed: 0, passed: 3, total: 3, failing: [] }, 9)
    task.run(`UPDATE external_links SET created_at = ? WHERE id = ?`, at(0), link)
    task.item('step_result', { ...report([]), step: 'review', verdict: 'changes_requested', findings: [{ claim: 'No' }] }, 5)
    task.run(`UPDATE thread_items SET step = 'review' WHERE thread_id = ? AND json_extract(content, '$.step') = 'review'`, task.thread)
  },
  'issues it came from': (task) => {
    task.link('issue', 'linear', 1, {
      title: 'An issue',
      status: { name: 'In progress', category: 'started' },
      priority: { level: 'high', name: 'High' },
      container: 'Checkout',
    })
    task.link('issue', 'github', 2, { status: { category: 'strange' } }, { part_of: 1 })
    task.link('issue', 'jira_cloud', 3, { title: null, status: null, priority: null }, { part_of: 1 })
  },
  'part of its one issue': (task) => void task.link('issue', 'jira_cloud', 4, { title: 'Part of it' }, { part_of: 1 }),
  'a small change, its review still to read': (task) =>
    task.plan(`json_set(parameters, '$.smallChange', json('true'), '$.preset', 'Quick')`),
  'a small change read after its merge': (task) => {
    task.plan(`json_set(parameters, '$.smallChange', json('true'), '$.reviewAfterMerge', json('true'))`)
    task.change(`json_set(snapshot, '$.state', 'merged')`)
    const change = task.row(
      `SELECT url, json_extract(snapshot, '$.url') AS said FROM external_links WHERE task_id = ? AND kind = 'change'`,
      task.id,
    )
    if (change === undefined) return
    task.run('DELETE FROM merge_reviews WHERE url = ?', change.said ?? null)
    task.put('merge_reviews', {
      url: change.said ?? '',
      task_id: task.id,
      project_id: task.project(),
      number: 1,
      state: 'found',
      reviewer: JSON.stringify({ agentId: 'codex', model: null, effort: null, bringsBack: 'all' }),
      verdict: 'changes_requested',
      summary: 'Two things.',
      findings: JSON.stringify([{ claim: 'One' }, { claim: 'Two' }]),
      created_at: at(3),
      updated_at: at(4),
    })
  },
  'ready to ship, held for the person': (task) => task.run('UPDATE folders SET held_at = ? WHERE task_id = ?', at(20), task.id),
  'a Ship under way, reviewing': (task) =>
    void task.round({ ...PLAN, end: 'ready', ships: { from: {}, route: { review: true, far: 'merge' } } }, 'running', 20, [
      ['review', 'ready', 'running'],
      ['publish', 'ready', null],
    ]),
  'a Ship under way, merging': (task) =>
    void task.round({ ...PLAN, end: 'draft', ships: { from: {}, merges: true, at: 'merge', waiting: ['test'] } }, 'running', 21, [
      ['publish', 'succeeded', 'running'],
    ]),
  'a Ship whose push waits for the person': (task) =>
    void task.round({ ...PLAN, ships: { from: {} } }, 'running', 22, [['publish', 'ready', 'waiting_attention']]),
  'follow-ups, each said': (task) => {
    task.item('notice', { source: 'runtime', role: 'relayed', severity: 'info', title: 'Passed on', description: 'Do that too.' }, 23)
    const { execution } = task.round({ ...PLAN, publishes: true }, 'succeeded', 24, [
      ['implement', 'succeeded', 'succeeded'],
      ['review', 'succeeded', 'succeeded'],
      ['settle', 'succeeded', 'failed'],
      ['implement', 'cancelled', null],
    ])
    task.put('execution_graph_revisions', {
      project_id: task.project(),
      execution_id: execution,
      revision: 2,
      graph: JSON.stringify({ steps: [{ key: 'implement' }, { key: 'review' }] }),
      cause: 'patch',
      created_at: at(25),
    })
    task.round({ steps: [LEAD, { ...REVIEWER, skipped: true }], reason: null }, 'cancelled', 26, [['implement', 'cancelled', 'cancelled']])
  },
  'a follow-up that waits for a place': (task) =>
    void task.round({ ...PLAN, publishes: true, here: true }, 'running', 30, [
      ['implement', 'ready', 'held', 'machine_busy', { since: at(30), place: { how: 'start' } }],
    ]),
  'a step that waits, no one said since when': (task) =>
    void task.round({ ...PLAN, end: 'ready' }, 'running', 29, [
      ['implement', 'succeeded', 'succeeded'],
      ['review', 'ready', 'held', 'machine_busy'],
    ]),
  'a follow-up under way, its review to come': (task) =>
    void task.round({ ...PLAN, publishes: true, end: 'draft' }, 'running', 31, [['implement', 'ready', 'running']]),
  suspended: (task) => void task.round(PLAN, 'suspended', 32, [['implement', 'ready', 'cancelled']]),
  'a plan still to start': (task) =>
    task.put('task_plans', {
      id: task.name('plan'),
      project_id: task.project(),
      task_id: task.id,
      workflow_version_id: task.latest().workflow_version_id,
      parameters: JSON.stringify({ ...PLAN, end: 'draft' }),
      proposed_by_actor_id: task.person,
      state: 'proposed',
      proposed_at: at(33),
    }),
  'a plan that ends here': (task) => task.plan(`json_remove(json_set(parameters, '$.here', json('true')), '$.end')`),
  'a plan that ends pushed': (task) => task.plan(`json_set(parameters, '$.end', 'none')`),
  'a plan nobody can read': (task) => task.plan(`json_set(parameters, '$.steps', 7)`),
  'work on a worker, moving here': (task) =>
    task.plan(`json_set(parameters, '$.workerId', 'wrk_far', '$.movingTo', json('{"to":"This computer"}'))`),
  'moving to Local': (task) => {
    task.run(`UPDATE folders SET moving_to = 'checkout' WHERE task_id = ?`, task.id)
    const folder = String(task.row('SELECT id FROM folders WHERE task_id = ? LIMIT 1', task.id)?.id)
    task.fact('folder.move_waits', 'folder', folder, { why: 'Earlier.' }, 34)
    task.fact(
      'folder.move_waits',
      'folder',
      folder,
      { why: 'The checkout is on another branch.', seen: { branch: 'main', head: 'abc' } },
      35,
    )
  },
  'several changes, one stacked': (task) => {
    const folder = task.row('SELECT * FROM folders WHERE task_id = ? LIMIT 1', task.id)
    if (folder === undefined) return
    const [second, third] = [task.name('ws'), task.name('ws')]
    task.put('folders', {
      ...folder,
      id: second,
      name: 'Second',
      branch: `${folder.branch}-2`,
      toward: folder.branch ?? null,
      held_at: at(36),
      path: `${folder.path}-gone`,
    })
    task.put('folders', {
      ...folder,
      id: third,
      name: null,
      branch: `${folder.branch}-3`,
      waits_for: second,
      state: 'away',
      path: `${folder.path}-far`,
    })
    task.put('helpers', {
      id: task.name('help'),
      task_id: task.id,
      project_id: task.project(),
      thread_id: task.name('thr'),
      folder_id: second,
      name: 'Tests',
      brief: 'Write them.',
      agent_id: 'codex',
      state: 'working',
      started_at: at(37),
      asked_at: asked,
    })
  },
  'helpers, at work and done': (task) => {
    for (const [name, model, state, minute] of [
      ['Early', 'small', 'done', -90],
      ['Docs', null, 'working', 38],
      ['Search', 'small', 'failed', 39],
    ] as const)
      task.put('helpers', {
        id: task.name('help'),
        task_id: task.id,
        project_id: task.project(),
        thread_id: task.name('thr'),
        name,
        brief: 'Do it.',
        agent_id: 'claude_code',
        model,
        state,
        started_at: at(minute),
        asked_at: state === 'working' ? asked : null,
        ended_at: state === 'working' ? null : at(minute + 2),
      })
  },
  'its folder removed': (task) => {
    const { path } = task.row('SELECT path FROM folders WHERE task_id = ? LIMIT 1', task.id) as { path: string }
    task.run(`UPDATE folders SET state = 'cleaned', cleaned_at = ?, path = ? WHERE task_id = ?`, at(40), `${path}-removed`, task.id)
  },
  'its folder coming back': (task) =>
    task.run(`UPDATE folders SET cleaned_at = ?, setup = NULL, state = 'ready' WHERE task_id = ?`, at(41), task.id),
  'work on no branch yet': (task) => task.run('UPDATE folders SET branched_at = NULL WHERE task_id = ?', task.id),
  'none pushed, its change forgotten': (task) => task.forgetChange(),
  'merged here, with no pull request': (task) => {
    task.forgetChange()
    task.run('UPDATE folders SET base_commit = NULL WHERE task_id = ?', task.id)
  },
  'a review of someone else’s': (task) => {
    const link = task.row(`SELECT connection_id, product FROM external_links WHERE task_id = ? AND kind = 'change'`, task.id)
    task.forgetChange()
    task.run(`UPDATE folders SET access = 'read', trust = 'safe' WHERE task_id = ?`, task.id)
    const said = {
      repository: ['meridian', 'api'],
      number: 9,
      url: 'https://github.com/meridian/api/pull/9',
      title: 'Theirs',
      author: 'someone',
      member: false,
      fork: null,
      outside: true,
      head: 'a'.repeat(40),
      base: 'main',
      baseCommit: 'b'.repeat(40),
      additions: 1,
      deletions: null,
      changedFiles: 1,
      words: { noun: 'pull request', short: 'PR', prefix: '#' },
    }
    task.link('review', 'github', 9, said, { connection_id: link?.connection_id ?? null })
    task.put('review_drafts', {
      id: task.name('rdr'),
      project_id: task.project(),
      task_id: task.id,
      thread_id: task.thread,
      connection_id: link?.connection_id ?? '',
      product: 'github',
      repository: JSON.stringify(said.repository),
      number: 9,
      url: said.url,
      title: said.title,
      author: said.author,
      outside: 1,
      head_commit: said.head,
      suggested: 'comment',
      verdict: 'changes',
      summary: 'Two things.',
      comments: JSON.stringify([
        { id: 'one', severity: 'blocking', body: 'No.', path: 'a.ts', line: 1, kept: true },
        { id: 'two', severity: 'nit', body: 'Hm.', path: 'b.ts', line: 3, kept: false },
      ]),
      state: 'pending',
      drafted_by_actor_id: task.person,
      created_at: at(68),
      updated_at: at(68),
    })
  },
  done: (task) => task.run(`UPDATE tasks SET state = 'done', settled_at = ? WHERE id = ?`, at(42), task.id),
  abandoned: (task) => task.run(`UPDATE tasks SET state = 'abandoned', settled_at = ? WHERE id = ?`, at(43), task.id),
  'its own rules': (task) =>
    task.run('UPDATE tasks SET allow_everything = 1, resolve_conflicts = 0, request = ? WHERE id = ?', 'Do it.', task.id),
  'a goal its lead works toward': (task) =>
    task.put('thread_goals', {
      thread_id: task.thread,
      generation: 2,
      objective: 'All of it passes.',
      status: 'active',
      rounds: 3,
      round_limit: 20,
      progress: 'Half of it.',
      set_by: 'window',
    }),
  'screenshots its lead handed, some posted': (task) => {
    task.item('step_result', report([shot('Home', { before: { ...shot('Old home') } }), shot('Settings')]), 44, { step: 'implement' })
    task.item('step_result', report([shot('Settings', { description: 'Again.' })], { gallery: { mode: 'patch', drop: ['Home'] } }), 45, {
      step: 'implement',
    })
    const link = task.row(`SELECT id FROM external_links WHERE task_id = ? AND kind = 'change'`, task.id)?.id
    if (typeof link !== 'string') return
    task.put('pull_request_pictures', {
      link_id: link,
      project_id: task.project(),
      comment_id: '77',
      comment_url: 'https://github.com/meridian/api/pull/1#issuecomment-77',
      shown: JSON.stringify([{ key: 'settings', digest: DIGEST, caption: 'Settings' }]),
      left_out: JSON.stringify(['home']),
      posted_at: at(46),
      failed: task.number % 2 === 0 ? null : 'It was refused.',
      updated_at: at(46),
    })
  },
  'questions and what it may not do': (task) => {
    const calls = [
      ['question', { message: 'Which one?\nThere are two ways.', fields: [{ key: 'a', question: 'Which?', kind: 'text', options: [] }] }],
      ['stuck', { step: 'review', why: 'crashed', detail: 'It died.', agentId: 'codex', round: 1, open: 2 }],
      ['checkout', { repository: 'api', holdup: 'changes' }],
    ] as const
    calls.forEach(([kind, payload], index) =>
      task.put('attention_requests', {
        id: task.name('attn'),
        project_id: task.project(),
        task_id: task.id,
        kind,
        addressee_actor_id: task.person,
        payload: JSON.stringify(payload),
        state: 'open',
        created_at: at(47 + index),
        thread_id: task.thread,
        provider_session_id: String(task.row('SELECT id FROM provider_sessions WHERE thread_id = ? LIMIT 1', task.thread)?.id),
      }),
    )
  },
  'a session starting': (task) =>
    void task.session('starting', 50, {
      effort: 'high',
      config: JSON.stringify({
        options: [
          { id: 'mode', values: ['ask'] },
          { id: 'model', values: ['big', 'small', 7] },
        ],
      }),
    }),
  'its last start failed': (task) => void task.session('failed', 51, { ended_at: at(52), model: 'other' }),
  'its last turn failed': (task) =>
    task.run(
      `UPDATE turn_deliveries SET state = 'failed' WHERE id = (SELECT id FROM turn_deliveries WHERE thread_id = ? ORDER BY requested_at DESC, rowid DESC LIMIT 1)`,
      task.thread,
    ),
  'a compaction waiting': (task) => void task.words('/compact', 'queued', 53),
  'waiting for a place': (task) => task.run('UPDATE threads SET waits_for_place = ? WHERE id = ?', at(54), task.thread),
  'turns it can be taken back to': (task) =>
    task.run(
      `UPDATE turn_deliveries SET checkpoints = '[{"folder":"a","before":"1","after":"2"}]' WHERE thread_id = ? AND state NOT IN ('pending', 'delivered')`,
      task.thread,
    ),
  'held until its usage is back': (task) =>
    void task.round(PLAN, 'running', 55, [
      [
        'implement',
        'ready',
        'held',
        'usage_limit',
        { heldFor: 'claude_code', until: at(120), why: 'nothing_free', account: 'acct_1', left: 3 },
      ],
    ]),
  'held until it is connected': (task) =>
    void task.round(PLAN, 'running', 56, [
      [
        'implement',
        'ready',
        'held',
        'agent_unavailable',
        { heldFor: 'codex', offline: false, until: at(121), failure: 'Cut off.', local: { words: 'Here.' } },
      ],
    ]),
  'held for its checkout': (task) =>
    void task.round(PLAN, 'running', 57, [
      [
        'implement',
        'ready',
        'held',
        'checkout',
        { since: at(57), place: { how: 'start' }, waits: { repository: 'api', task: null, why: 'changes' } },
      ],
    ]),
  'in the checkout itself': (task) => task.run(`UPDATE folders SET kind = 'checkout' WHERE task_id = ?`, task.id),
  'a chat of its own': (task) => {
    task.run(`UPDATE tasks SET shelf = 'scratch' WHERE id = ?`, task.id)
    task.plan(`json_set(parameters, '$.aside', json('true'))`)
  },
  'about an artifact': (task) => {
    const canvas = task.name('cnv')
    task.put('canvases', {
      id: canvas,
      project_id: task.project(),
      name: `drawing-${task.number}`,
      title: 'Drawing',
      kind: 'html',
      created_by_actor_id: task.person,
      created_at: at(58),
    })
    task.run('UPDATE tasks SET artifact_chat = 1, artifact_canvas_id = ? WHERE id = ?', canvas, task.id)
  },
  'waiting for others, others waiting for it': (task) => {
    const [first, second] = task.store
      .prepare(
        `SELECT k.id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task' WHERE k.id <> ? ORDER BY k.created_at, k.id LIMIT 2`,
      )
      .all(task.id) as Array<{ id: string }>
    if (first === undefined || second === undefined) return
    const [draft, thread] = [task.name('task'), task.name('thr')]
    task.copy('tasks', task.id, {
      id: draft,
      slug: `drafted-${task.number}`,
      title: 'Drafted',
      state: 'draft',
      settled_at: null,
      parent_task_id: null,
    })
    task.copy('threads', task.thread, { id: thread, task_id: draft })
    const wait = (task_id: string, on_task_id: string, cleared_at: string | null) =>
      task.put('task_waits', { task_id, on_task_id, created_at: at(59), cleared_at })
    wait(task.id, first.id, null)
    wait(task.id, second.id, at(60))
    wait(draft, task.id, null)
  },
  'made a change of a quick task': (task) => task.fact('task.made_change', 'task', task.id, {}, 65),
  'waiting for what is outside': (task) =>
    void task.round(PLAN, 'running', 66, [
      [
        'implement',
        'ready',
        'held',
        'external',
        {
          externalWait: {
            reason: 'The other pull request.',
            conditions: [{ target: { kind: 'time', at: at(300) }, seen: null }],
            mode: 'all',
            since: at(66),
            deadline: at(5_000),
            nextCheck: at(4_000),
            lastCheck: null,
            failures: 0,
            error: null,
          },
        },
      ],
    ]),
  'a conflict its lead couldn’t resolve': (task) =>
    task.put('conflict_resolutions', {
      id: task.name('cres'),
      project_id: task.project(),
      task_id: task.id,
      pull_request_url: null,
      conflicts: JSON.stringify([
        { repository: 'api', name: 'api', branch: 'main', ref: 'main', target: 'a'.repeat(40), from: 'b'.repeat(40), files: ['a.ts'] },
      ]),
      attempt: 2,
      state: 'failed',
      failure: 'It gave up.',
      ended: '[]',
      created_at: at(67),
      updated_at: at(67),
      settled_at: at(67),
    }),
  'asked with pictures and files': (task) => {
    const input = task.words('Do it as in this picture.', 'delivered', 2)
    task.item(
      'user_message',
      {
        text: 'Do it as in this picture.',
        links: [],
        pictures: [{ sha256: DIGEST, mediaType: 'image/png', bytes: 12, width: 4, height: 3, name: 'as-is.png' }],
        files: [
          { id: 'file_1', name: 'notes.txt', kind: 'file', mediaType: 'text/plain', bytes: 9, entries: null, path: '/tmp/notes.txt' },
        ],
      },
      2,
      { user_input_id: input },
    )
    task.put('task_request_inputs', { project_id: task.project(), task_id: task.id, position: 9, user_input_id: input })
  },
  'nothing built, its pull request closed': (task) => task.change(`json_set(snapshot, '$.state', 'closed')`),
  'stopped, its pull request mergeable': (task) => {
    task.change(
      `json_set(snapshot, '$.draft', json('false'), '$.conflicts', json('false'), '$.checks.outcome', 'passed', '$.checks.passed', 1, '$.checks.total', 1)`,
    )
    task.run(`UPDATE runs SET state = 'suspended', ended_at = NULL WHERE id = ?`, task.latest().id)
  },
  'its lead answered since it was read': (task) => {
    const last = task.row('SELECT * FROM turn_deliveries WHERE thread_id = ? ORDER BY requested_at DESC, rowid DESC LIMIT 1', task.thread)
    if (last === undefined) return
    task.run('UPDATE tasks SET seen_at = ? WHERE id = ?', at(61), task.id)
    const turn = task.name('turn')
    task.put('turn_deliveries', {
      ...last,
      id: turn,
      heads: '{}',
      node_attempt_id: null,
      origin: 'person',
      state: 'completed',
      requested_at: at(62),
      delivered_at: at(62),
      ended_at: at(63),
    })
    task.item('agent_message', { text: 'It is so.' }, 63, { delivery_id: turn })
  },
  'what it runs, kept by each': (task) => {
    const binding = String(task.row('SELECT binding_id FROM folders WHERE task_id = ? LIMIT 1', task.id)?.binding_id)
    const agent = String(task.row(`SELECT id FROM actors WHERE kind <> 'person' LIMIT 1`)?.id)
    for (const [index, [name, command, kept, dropped]] of (
      [
        ['Web', 'bun run dev', task.person, null],
        [null, 'bun run worker', agent, null],
        ['Old', 'make', agent, at(64)],
      ] as const
    ).entries())
      task.put('runnables', {
        id: task.name('rnbl'),
        project_id: task.project(),
        binding_id: binding,
        name,
        command,
        position: 20 + index,
        kept_by_actor_id: kept,
        created_at: at(63),
        dropped_at: dropped,
        dropped_by_actor_id: dropped === null ? null : agent,
        task_id: index === 1 ? null : task.id,
      })
  },
  'started by another, starting others': (task) => {
    const other = task.row('SELECT id FROM tasks WHERE id <> ? ORDER BY id LIMIT 1', task.id)?.id
    if (typeof other === 'string') task.run('UPDATE tasks SET parent_task_id = ? WHERE id = ?', other, task.id)
    const child = task.row(
      'SELECT id FROM tasks WHERE id <> ? AND id <> ? AND parent_task_id IS NULL ORDER BY id DESC LIMIT 1',
      task.id,
      other ?? '',
    )?.id
    if (typeof child === 'string') task.run('UPDATE tasks SET parent_task_id = ? WHERE id = ?', task.id, child)
  },
}

export const ways = Object.keys(WAYS)

/** Those whose worktree is as its branch began, nothing of its own in it. */
export const AS_IT_BEGAN = ['nothing built, its pull request closed', 'merged here, with no pull request']
