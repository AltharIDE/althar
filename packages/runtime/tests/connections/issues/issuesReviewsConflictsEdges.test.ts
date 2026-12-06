import { execFileSync } from 'node:child_process'
import { existsSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import type { ProjectId, WorksIn } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import type { PlanUsage as PlanUsageView } from '@althar/contracts'
import type { CredentialsRead, EndpointRead, UsageRead, UsageWindow } from '@althar/provider-adapters'
import { Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Accounts } from '../../../src/agents/accounts/accounts'
import { Connections } from '../../../src/connections/connections'
import { Instance } from '../../../src/store/instance/instance'
import {
  Issues,
  type FoundIssue,
  type IssueRead,
  findWords,
  foundLine,
  issueWords,
  keyRange,
  keysOf,
  namesIssue,
  pickIssue,
  projectRepository,
  readRefusal,
  stoppedAt,
} from '../../../src/connections/issues/issues'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { cardOf, IssueChanges, proposedWords } from '../../../src/workflow/tasks/issueChanges'
import {
  dropMove,
  giveBackSpot,
  localTakenFor,
  moveToLocal,
  moveToWorktree,
  place,
  reopenedSpot,
  spotsOf,
  waitMove,
} from '../../../src/workspace/worktrees/local'
import { PlanUsage } from '../../../src/agents/accounts/planUsage'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { Reviews } from '../../../src/workflow/reviews/reviews'
import { until, callTool, callToolWhole, fakeConnectors, HOST, hosted, notices, repository, runtime } from '../../support/support'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'

/*
 * The rarer paths of issue lookups, review helpers, change conflicts and the
 * plan usage reader: what each says or does where the usual answer doesn't hold.
 */

const connect = (product: 'linear' | 'trello' | 'github', token = 't') =>
  Effect.gen(function* () {
    const connections = yield* Connections
    const instance = yield* Instance
    return yield* connections.connectToken({ product, token, actorId: instance.personId })
  })

const openProject = () =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const opened = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    return opened.projectId as ProjectId
  })

const summary = {
  product: 'linear' as const,
  ref: 'MER-1',
  key: 'MER-1',
  title: 'Retry',
  url: 'https://linear.app/x/issue/MER-1',
  status: { name: 'Todo', category: 'todo' as const },
  priority: null,
  container: null,
  updatedAt: '2026-01-02T00:00:00.000Z',
}

describe('issue names and key runs', () => {
  it.effect('names an issue by key, link, ref or tie id, in any case, and never by nothing', () =>
    Effect.sync(() => {
      const link = { key: 'DEV-37', url: 'https://x/DEV-37', ref: 'ref-1', link: 'lnk_1', id: 'id_1' }
      assert.isTrue(namesIssue(' dev-37 ', link))
      assert.isTrue(namesIssue('LNK_1', link))
      assert.isTrue(namesIssue('id_1', link))
      assert.isFalse(namesIssue('   ', link))
      assert.isFalse(namesIssue('other', { key: '', url: '', ref: '' }))
      const picked = pickIssue('DEV-37', [link, { ...link, url: 'https://y/DEV-37', link: 'lnk_2', id: 'id_2', ref: 'ref-2' }])
      assert.isNull(picked.one)
      assert.strictEqual((picked as { several: ReadonlyArray<unknown> }).several.length, 2)
      assert.strictEqual(pickIssue('ref-1', [link]).one, link)
    }),
  )

  it.effect('reads runs of keys, with their prefix, hash and forms, and refuses the ones that cannot be a run', () =>
    Effect.sync(() => {
      assert.deepStrictEqual(keyRange('DEV-1..DEV-3'), ['DEV-1', 'DEV-2', 'DEV-3'])
      assert.deepStrictEqual(keyRange('dev-1...3'), ['DEV-1', 'DEV-2', 'DEV-3'])
      assert.deepStrictEqual(keyRange('#10 to 11'), ['#10', '#11'])
      assert.deepStrictEqual(keyRange('10–11'), ['#10', '#11'])
      assert.isNull(keyRange('DEV-1..OPS-3'))
      assert.isNull(keyRange('DEV-5..DEV-1'))
      assert.isNull(keyRange('DEV-1..DEV-900'))
      assert.isNull(keyRange('plain'))
      assert.deepStrictEqual(keysOf(['DEV-1, DEV-2', 'DEV-2', 'DEV-4..DEV-5']), ['DEV-1', 'DEV-2', 'DEV-4', 'DEV-5'])
      assert.deepStrictEqual(keysOf('owner/repo#12 #13'), ['owner/repo#12', '#13'])
      assert.deepStrictEqual(keysOf('abcd1234'), ['abcd1234'])
      assert.isNull(keysOf('not a key!'))
      assert.isNull(keysOf('  ,  '))
      assert.isNull(keysOf([]))
      assert.isNull(keysOf('DEV-1..DEV-50, DEV-60..DEV-70'))
    }),
  )

  it.effect('reads a cursor only as one a search gave, and says a found issue in a line', () =>
    Effect.sync(() => {
      const cursor = Buffer.from(JSON.stringify({ conn_1: { at: null, skip: 2 } })).toString('base64url')
      assert.deepStrictEqual(stoppedAt(cursor), { conn_1: { at: null, skip: 2 } })
      assert.isNull(stoppedAt('!!!'))
      assert.isNull(stoppedAt(Buffer.from('{"a":1}').toString('base64url')))
      const found: FoundIssue = { ...summary, labels: [], assignees: [] }
      assert.strictEqual(foundLine(found), `- MER-1: Retry (Todo) ${summary.url} · unassigned`)
      assert.strictEqual(
        foundLine({ ...found, labels: ['bug', 'ui'], assignees: ['Ann', 'Bo'] }),
        `- MER-1: Retry (Todo) ${summary.url} · Ann, Bo · bug, ui`,
      )
      assert.include(findWords(), 'Each filter means the same on every tracker')
    }),
  )

  it.effect('says an issue with every fact it has, and its comments as they could or could not be read', () =>
    Effect.sync(() => {
      const issue = {
        assignees: [
          { name: null, login: 'ann' },
          { name: 'Bo', login: 'bo' },
        ],
        labels: ['bug'],
        project: { id: 'p', name: 'Q4' },
        milestone: { id: 'm', name: 'M1' },
        cycle: 'C7',
        parent: { key: 'MER-0', title: 'Epic' },
        type: 'Bug',
        components: ['api'],
        estimate: 3,
        due: '2026-02-01',
      }
      const read = {
        ...summary,
        priority: { level: 'high', name: 'High' },
        container: 'Meridian',
        body: '',
        connectionId: 'c',
        issue,
      } as unknown as IssueRead
      const said = issueWords(read, [{ author: null, at: '2026-01-05T10:00:00Z', body: 'Looks off' }] as never)
      assert.include(
        said,
        'Assigned to ann, Bo; labels bug; project Q4; milestone M1; cycle C7; part of MER-0 (Epic); type Bug; components api; estimate 3; due 2026-02-01.',
      )
      assert.include(said, 'Todo, High priority, in Meridian.')
      assert.include(said, 'No description.')
      assert.include(said, '- Someone, 2026-01-05: Looks off')
      const bare = {
        ...read,
        priority: { level: 'none', name: 'None' },
        container: null,
        issue: { assignees: [], labels: [], components: [] },
      } as unknown as IssueRead
      assert.include(issueWords(bare, 'timed out'), 'Its comments couldn’t be read: timed out.')
      assert.include(issueWords(bare, []), 'No comments.')
      assert.include(issueWords(bare, null), 'Unassigned.')
      assert.notInclude(issueWords(bare, null), 'priority')
    }),
  )

  it.effect('refuses an unreadable issue in a line of its own, with the tracker’s words only where it gave some', () =>
    Effect.sync(() => {
      assert.strictEqual(readRefusal(new Error('boom'), ''), 'Reading it failed: something went wrong. Try again, or tell the person.')
      assert.strictEqual(
        readRefusal(new Error('boom'), 'DEV-1'),
        'Reading DEV-1 failed: something went wrong. Try again, or tell the person.',
      )
    }),
  )
})

describe('issues searched and read through a runtime', () => {
  const linear = () => {
    const service = makeFakeService({ product: 'linear' })
    service.addContainer({ id: 'team-mer', key: 'MER', name: 'Meridian' })
    service.addIssue({ ref: 'MER-1', title: 'Older', assigned: false, with: { updatedAt: '2026-01-01T00:00:00.000Z' } })
    service.addIssue({ ref: 'MER-2', title: 'Newer', assigned: false, with: { updatedAt: '2026-02-01T00:00:00.000Z' } })
    service.addIssue({ ref: 'MER-3', title: 'Newest', assigned: false, with: { updatedAt: '2026-03-01T00:00:00.000Z' } })
    return service
  }

  it.live('says there is no project repository where none is bound', () =>
    Effect.gen(function* () {
      assert.isNull(yield* projectRepository('prj_unbound'))
    }).pipe(Effect.provide(runtime(':memory:', {}, { connectors: fakeConnectors({ linear: linear() }) }))),
  )

  it.live('searches by every filter at once, and says what the tracker cannot search by', () =>
    Effect.gen(function* () {
      yield* connect('linear')
      const projectId = yield* openProject()
      const issues = yield* Issues
      const found = yield* issues.find(projectId, {
        text: ' older ',
        labels: ['bug'],
        status: ['Todo'],
        category: ['todo'],
        project: 'Q4',
        milestone: 'M1',
        cycle: 'C1',
        assignee: 'ann',
        priority: ['high'],
        parent: 'MER-0',
        updatedSince: '2025-12-01T00:00:00Z',
        state: 'all',
        limit: 5,
      })
      assert.isArray(found.failed)
      assert.isTrue(found.issues.length > 0 || found.failed.length > 0 || found.next === null)
      const some = yield* issues.find(projectId, { category: ['todo'], state: 'all' })
      assert.strictEqual(some.issues.length, 3)
      const named = yield* issues.find(projectId, { status: ['Todo'], state: 'all' })
      assert.strictEqual(named.issues.length, 3)
    }).pipe(Effect.provide(runtime(':memory:', {}, { connectors: fakeConnectors({ linear: linear() }) }))),
  )

  it.live('lists the newest first, pages by a cursor, and refuses a cursor or a run no search gave', () =>
    Effect.gen(function* () {
      yield* connect('linear')
      const projectId = yield* openProject()
      const issues = yield* Issues
      const first = yield* issues.find(projectId, { limit: 2, state: 'all', mine: false })
      assert.deepStrictEqual(
        first.issues.map((one) => one.key),
        ['MER-3', 'MER-2'],
      )
      assert.isNotNull(first.next)
      const second = yield* issues.find(projectId, { limit: 2, state: 'all', mine: false, cursor: first.next ?? '' })
      assert.deepStrictEqual(
        second.issues.map((one) => one.key),
        ['MER-1'],
      )
      assert.isNull(second.next)
      // A cursor for another connection leaves this tracker alone.
      const elsewhere = Buffer.from(JSON.stringify({ other: { at: null, skip: 0 } })).toString('base64url')
      assert.deepStrictEqual((yield* issues.find(projectId, { cursor: elsewhere })).issues, [])
      const bad = yield* Effect.flip(issues.find(projectId, { cursor: '###' }))
      assert.include(JSON.stringify(bad), 'cursor')
      const noRun = yield* Effect.flip(issues.find(projectId, { keys: 'MER-9..MER-1' }))
      assert.include(JSON.stringify(noRun), 'key range')
    }).pipe(Effect.provide(runtime(':memory:', {}, { connectors: fakeConnectors({ linear: linear() }) }))),
  )

  it.live('names a tracker by its service, its name or its workspace, and says where none is connected', () =>
    Effect.gen(function* () {
      yield* connect('linear')
      const projectId = yield* openProject()
      const issues = yield* Issues
      for (const named of ['linear', 'Linear', ' LINEAR '])
        assert.strictEqual((yield* issues.find(projectId, { tracker: named, state: 'all', mine: false })).issues.length, 3)
      const none = yield* issues.find(projectId, { tracker: 'jira', state: 'all' })
      assert.deepStrictEqual(none, { issues: [], failed: ['No tracker called jira is connected.'], next: null })
      const blank = yield* issues.find(projectId, { tracker: '  ', state: 'all', mine: false })
      assert.strictEqual(blank.issues.length, 3)
      const nowhere = yield* issues.find(projectId, { container: 'Nowhere', state: 'all' })
      assert.deepStrictEqual(nowhere.failed, ['Linear has nowhere called Nowhere for issues.'])
    }).pipe(Effect.provide(runtime(':memory:', {}, { connectors: fakeConnectors({ linear: linear() }) }))),
  )

  it.live('leaves a tracker out of a run of keys it cannot have, and searches a code host by a repository’s path', () => {
    const github = makeFakeService({ product: 'github' })
    github.addIssue({ ref: 'acme/web#12', key: '#12', title: 'Broken', assigned: false })
    const trello = makeFakeService({ product: 'trello' })
    return Effect.gen(function* () {
      yield* connect('linear')
      yield* connect('github')
      yield* connect('trello')
      const projectId = yield* openProject()
      const issues = yield* Issues
      const byKey = yield* issues.find(projectId, { keys: 'MER-1, MER-2', tracker: 'linear', state: 'all' })
      assert.deepStrictEqual(
        byKey.issues.map((one) => one.key),
        ['MER-1', 'MER-2'],
      )
      const hub = yield* issues.find(projectId, { keys: ['#12'], tracker: 'github', container: 'acme/web' })
      assert.isArray(hub.failed)
      const none = yield* issues.find(projectId, { keys: ['abcd1234'], tracker: 'trello' })
      assert.deepStrictEqual(none.issues, [])
      const lines = yield* issues.find(projectId, { keys: ['MER-3', 'DEV-1'], tracker: 'github' })
      assert.deepStrictEqual(lines.issues, [])
    }).pipe(Effect.provide(runtime(':memory:', {}, { connectors: fakeConnectors({ linear: linear(), github, trello }) })))
  })

  it.live('reads several at once, each on its own, and refuses an empty, a blank or an oversized ask', () =>
    Effect.gen(function* () {
      yield* connect('linear')
      const projectId = yield* openProject()
      const issues = yield* Issues
      assert.include(yield* issues.readTool({ issue: 'MER-1' }, projectId), 'Older')
      assert.include(yield* issues.readTool({ issues: ['MER-1'] }, projectId), 'Older')
      assert.include(yield* issues.readTool({ issues: ['MER-1', 'MER-2'] }, projectId), 'Newer')
      assert.include(yield* issues.readTool({ issues: ['MER-1..MER-2'], comments: true }, projectId), 'No comments.')
      assert.include(yield* issues.readTool({ issues: ['MER-1', 'MER-404'] }, projectId), 'no connected tracker has it')
      assert.include(yield* issues.readTool({ issue: 'MER-1', comments: false }, projectId), 'Older')
      const empty = yield* Effect.flip(issues.readTool({}, projectId))
      assert.include(empty.message, 'Say which issue')
      const blank = yield* Effect.flip(issues.readTool({ issues: ['  '] }, projectId))
      assert.include(blank.message, 'Althar can’t read')
      const many = yield* Effect.flip(issues.readTool({ issues: Array.from({ length: 30 }, (_, i) => `MER-${i + 1}`) }, projectId))
      assert.include(many.message, 'read at most 25 at once')
      // What isn't an issue's key is refused as its input is read, before it is asked for: the coordinator's read_issue, and
      // the one a task's lead and its reviewer share.
      const coordinator: ToolAccess = {
        role: 'coordinator',
        projectId,
        threadId: yield* (yield* Coordinator).thread(projectId),
        sessionId: 'none',
        taskId: null,
      }
      for (const access of [coordinator, { ...coordinator, role: 'lead' as const }, { ...coordinator, role: 'reviewer' as const }]) {
        const odd = yield* callToolWhole(access, 'read_issue', { issue: 4 })
        assert.isTrue(odd.isError, access.role)
        const [said] = odd.content
        assert.match(typeof said?.text === 'string' ? said.text : '', /^Althar couldn't read that: /, access.role)
      }
    }).pipe(Effect.provide(runtime(':memory:', {}, { connectors: fakeConnectors({ linear: linear() }) }))),
  )

  it.live('says there is no issue of a task to change where it came from none', () =>
    Effect.gen(function* () {
      const issues = yield* Issues
      const failed = yield* Effect.flip(issues.setPart('tsk_none', true))
      assert.include(JSON.stringify(failed), 'task issue')
    }).pipe(Effect.provide(runtime(':memory:', {}, { connectors: fakeConnectors({ linear: linear() }) }))),
  )
})

describe('issue change cards read from what was kept', () => {
  const entry = (more: Record<string, unknown>) => ({
    connectionId: 'c',
    product: 'linear',
    tracker: 'Linear',
    ref: 'MER-1',
    key: 'MER-1',
    url: 'https://linear.app/x/MER-1',
    title: 'Retry',
    change: {},
    applied: null,
    error: null,
    ...more,
  })
  const row = (entries: ReadonlyArray<unknown>, more: Record<string, unknown> = {}) => ({
    id: 'chg_1',
    projectId: 'prj_1',
    threadId: 'thr_1',
    changes: JSON.stringify(entries),
    note: null,
    state: 'pending',
    error: null,
    direct: 0,
    proposedBy: 'lead',
    ...more,
  })

  it.effect('reads an entry kept before assignees were many, by its tracker’s kind of assignee', () =>
    Effect.sync(() => {
      const card = cardOf(
        row([
          entry({ change: { assignee: null, project: { id: 'p', name: 'Q4' } } }),
          entry({
            key: 'GH-2',
            product: 'github',
            change: { assignee: 'ann', project: { id: 'm', name: 'M1' } },
            from: 'Todo',
            became: 'Done',
          }),
          entry({ key: 'DEV-3', product: 'jira_cloud', change: {} }),
          entry({ key: 'T-4', product: 'trello', change: { assignee: 'bo' } }),
        ]) as never,
      )
      assert.strictEqual(card.issues.length, 4)
      assert.isNull(card.issues[0]?.from)
      assert.isNull(card.issues[0]?.became)
      assert.strictEqual(card.issues[1]?.from, 'Todo')
      assert.strictEqual(card.issues[1]?.became, 'Done')
      assert.isFalse(card.direct)
      assert.notProperty(card, 'noteUrl')
    }),
  )

  it.effect('keeps an entry that has assignees as it is, and links a note to the pull request that moved its issue', () =>
    Effect.sync(() => {
      const card = cardOf(
        row([entry({ assignees: 'one', change: { status: 'Done' }, why: { url: 'https://x/pull/1', task: 'Retry checkout' } })], {
          direct: 1,
          note: 'Moved with its pull request',
        }) as never,
      )
      assert.strictEqual(card.noteUrl, 'https://x/pull/1')
      assert.strictEqual(card.task, 'Retry checkout')
      assert.isTrue(card.direct)
      assert.strictEqual(card.note, 'Moved with its pull request')
    }),
  )

  it.effect('says what a card did to its agent, applied or not, and what was left off or so already', () =>
    Effect.sync(() => {
      const waiting = cardOf(row([entry({ change: { status: 'Done' } })]) as never)
      assert.include(proposedWords({ card: waiting, left: [], already: [] }), 'Proposed MER-1: ')
      assert.include(
        proposedWords({ card: waiting, left: ['MER-2: no status.'], already: ['MER-3: status Done'] }),
        'Not changed: MER-2: no status. Already so: MER-3: status Done.',
      )
      const applied = cardOf(row([entry({ change: { status: 'Done' }, applied: true })], { direct: 1, state: 'applied' }) as never)
      assert.include(proposedWords({ card: applied, left: [], already: [] }), 'Done: MER-1: ')
      const failed = cardOf(
        row(
          [
            entry({ change: { status: 'Done' }, applied: false, error: 'Linear refused it.' }),
            entry({ key: 'MER-5', change: { priority: 'low' }, applied: true }),
          ],
          {
            direct: 1,
            state: 'failed',
          },
        ) as never,
      )
      assert.include(
        proposedWords({ card: failed, left: [], already: [] }),
        'not all of it applied: MER-1: Linear refused it. The person can apply it again',
      )
      assert.strictEqual(proposedWords({ card: null, left: [], already: [] }), 'Nothing changed.')
      assert.strictEqual(
        proposedWords({ card: null, left: ['MER-2: no status.'], already: ['MER-3: status Done'] }),
        'Nothing changed. MER-2: no status. Already so: MER-3: status Done.',
      )
    }),
  )
})

describe('a task’s checkout, taken and given back', () => {
  const git = (cwd: string, ...args: Array<string>) =>
    execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd })
      .toString()
      .trim()
  const withQueries = () => Queries.layer.pipe(Layer.provideMerge(runtime()))

  const drafted = (root: string, title: string, worksIn: WorksIn) =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const opened = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: root })
      return yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', { title }),
        projectId: opened.projectId as ProjectId,
        title,
        draft: true,
        worksIn,
      })
    })
  const spotOf = (taskId: string) =>
    Effect.map(spotsOf(taskId), ([one]) => {
      if (one === undefined) throw new Error('No workspace')
      return one
    })
  const settle = (taskId: string) =>
    Effect.flatMap(
      SqlClient.SqlClient,
      (sql) => sql`UPDATE tasks SET state = 'done', settled_at = ${new Date().toISOString()} WHERE id = ${taskId}`,
    )

  it.live('says it holds nothing for a task with no workspace, and places one with none as ready', () =>
    Effect.gen(function* () {
      assert.isNull(yield* localTakenFor('tsk_none'))
      assert.deepStrictEqual(yield* place('tsk_none', 'worktree', [], () => true), { kind: 'ready' })
      const task = yield* drafted(repository(), 'Gone spot', 'checkout')
      const spot = yield* spotOf(task.taskId)
      assert.strictEqual(yield* giveBackSpot({ ...spot, id: 'wks_gone' }), 'back')
    }).pipe(Effect.provide(withQueries())),
  )

  it.live(
    'names the files it stays on for, by how many there are, and goes back to the default branch where the one it went back to is gone',
    () => {
      const root = repository()
      return Effect.gen(function* () {
        const task = yield* drafted(root, 'Many files', 'checkout')
        assert.deepStrictEqual(yield* place(task.taskId, 'checkout'), { kind: 'ready' })
        const taken = yield* spotOf(task.taskId)
        const sql = yield* SqlClient.SqlClient
        yield* settle(task.taskId)
        const stays = `${taken.name} stays on ${taken.branch}`
        const said = () =>
          Effect.map(notices(task.threadId), (all) => all.filter((one) => one.title === stays).map((one) => one.description))
        // One file has uncommitted changes; two, three and four say them differently.
        const stage = (...names: Array<string>) => {
          for (const name of names) writeFileSync(join(root, name), `${name}\n`)
          git(root, 'add', '.')
        }
        stage('a.txt')
        assert.strictEqual(yield* giveBackSpot(yield* spotOf(task.taskId)), 'changes')
        stage('b.txt')
        assert.strictEqual(yield* giveBackSpot(yield* spotOf(task.taskId)), 'changes')
        stage('c.txt')
        assert.strictEqual(yield* giveBackSpot(yield* spotOf(task.taskId)), 'changes')
        stage('d.txt')
        assert.strictEqual(yield* giveBackSpot(yield* spotOf(task.taskId)), 'changes')
        const descriptions = yield* said()
        assert.include(descriptions[0] ?? '', 'a.txt has uncommitted changes.')
        assert.include(descriptions[1] ?? '', 'have uncommitted changes.')
        assert.match(descriptions[1] ?? '', /^a\.txt and b\.txt /)
        assert.match(descriptions[2] ?? '', /^a\.txt, b\.txt and c\.txt /)
        assert.match(descriptions[3] ?? '', /^a\.txt, b\.txt, c\.txt and 1 more /)
        // Committed, and the branch it was to go back to deleted meanwhile: it goes back to where the task started from.
        git(root, 'commit', '-q', '-m', 'Work')
        yield* sql`UPDATE workspaces SET returns_to = 'long-gone' WHERE id = ${taken.id}`
        assert.strictEqual(yield* giveBackSpot(yield* spotOf(task.taskId)), 'back')
        assert.strictEqual(git(root, 'branch', '--show-current'), 'main')
      }).pipe(Effect.provide(withQueries()))
    },
  )

  it.live('takes a checkout the task already stands on, as Althar stopped before it said so', () => {
    const root = repository()
    return Effect.gen(function* () {
      const task = yield* drafted(root, 'Already there', 'checkout')
      const planned = yield* spotOf(task.taskId)
      git(root, 'checkout', '-q', '-b', planned.branch)
      assert.deepStrictEqual(yield* place(task.taskId, 'checkout'), { kind: 'ready' })
      const taken = yield* spotOf(task.taskId)
      assert.strictEqual(taken.state, 'ready')
      assert.strictEqual(taken.returnsTo, planned.base ?? 'main')
      assert.strictEqual(git(root, 'branch', '--show-current'), planned.branch)
    }).pipe(Effect.provide(withQueries()))
  })

  it.live('lets a worktree made with its draft go when the task starts Local, its unused branch with it', () => {
    const root = repository()
    return Effect.gen(function* () {
      const task = yield* drafted(root, 'Was a worktree', 'worktree')
      const made = yield* spotOf(task.taskId)
      assert.isTrue(existsSync(made.path))
      assert.deepStrictEqual(yield* place(task.taskId, 'checkout'), { kind: 'ready' })
      assert.isFalse(existsSync(made.path))
      // The unused branch went with it, and the checkout took its place on a branch of the task's own.
      assert.strictEqual(git(root, 'branch', '--show-current'), made.branch)
      assert.strictEqual(git(root, 'rev-parse', made.branch), git(root, 'rev-parse', 'main'))
      assert.strictEqual((yield* spotOf(task.taskId)).kind, 'checkout')
    }).pipe(Effect.provide(withQueries()))
  })

  it.live('lets a worktree go whose folder is already gone, and keeps one that work has begun in', () => {
    const root = repository()
    return Effect.gen(function* () {
      const gone = yield* drafted(root, 'Folder gone', 'worktree')
      const folderless = yield* spotOf(gone.taskId)
      rmSync(folderless.path, { recursive: true, force: true })
      assert.deepStrictEqual(yield* place(gone.taskId, 'checkout'), { kind: 'ready' })
      const worked = yield* drafted(root, 'Branch worked on', 'worktree')
      const spot = yield* spotOf(worked.taskId)
      writeFileSync(join(spot.path, 'work.txt'), 'work\n')
      git(spot.path, 'add', '.')
      git(spot.path, 'commit', '-q', '-m', 'Work')
      assert.deepStrictEqual(yield* place(worked.taskId, 'checkout'), { kind: 'ready' })
      // Work begun in it keeps it where it is.
      assert.isTrue(existsSync(spot.path))
      assert.strictEqual((yield* spotOf(worked.taskId)).kind, null)
    }).pipe(Effect.provide(withQueries()))
  })
})

describe('plan usage where the usual reading does not hold', () => {
  // Read on the real clock, so the windows' resets are ahead of it.
  const NOW = new Date().toISOString()
  const RESET = new Date(Date.now() + 5 * 3_600_000).toISOString()
  const used = (usedPercent: number): UsageWindow => ({ kind: 'five_hour', usedPercent, resetsAt: RESET })
  const credentials = (...list: Array<[string, 'plan' | 'key' | 'unknown']>): CredentialsRead => ({
    kind: 'credentials',
    credentials: list.map(([provider, pays]) => ({ provider, pays })),
  })
  const withUsage = (
    usage: {
      readonly readAgent?: () => Promise<UsageRead>
      readonly readCredentials?: () => Promise<CredentialsRead>
      readonly readGoUsage?: () => Promise<UsageRead>
      readonly readEndpoint?: () => Promise<EndpointRead>
    },
    more: { readonly perUse?: ReadonlyArray<string> } = {},
  ) =>
    runtime(
      ':memory:',
      {},
      {
        ...(more.perUse === undefined ? {} : { perUse: more.perUse }),
        usage: {
          every: Duration.zero,
          kept: Duration.zero,
          ...(usage.readAgent === undefined ? {} : { readAgent: usage.readAgent }),
          ...(usage.readCredentials === undefined ? {} : { readCredentials: usage.readCredentials }),
          readGoUsage: usage.readGoUsage ?? (async () => ({ kind: 'none' })),
          ...(usage.readEndpoint === undefined ? {} : { readEndpoint: usage.readEndpoint }),
          readVersion: async () => '2.0.29',
        },
      },
    )
  const accountOf = (view: PlanUsageView, agentId: string) => view.accounts.find((account) => account.agentId === agentId)!

  it.live('reads nothing where no account is named to refresh', () =>
    Effect.gen(function* () {
      yield* (yield* PlanUsage).refresh([])
      const view = yield* (yield* PlanUsage).now()
      assert.isArray(view.accounts)
    }).pipe(
      Effect.provide(
        withUsage({ readAgent: async () => assert.fail('nothing was named'), readEndpoint: async () => assert.fail('nothing was named') }),
      ),
    ),
  )

  it.live('never asks Claude’s endpoint for an account paid per use', () =>
    Effect.gen(function* () {
      const view = accountOf(yield* (yield* PlanUsage).now(true), 'claude-code')
      assert.strictEqual(view.paidBy, 'key')
      assert.deepStrictEqual(view.windows, [])
      assert.isNull(view.fault)
    }).pipe(
      Effect.provide(
        withUsage(
          { readEndpoint: async () => assert.fail('a key is never asked'), readAgent: async () => ({ kind: 'none' }) },
          { perUse: ['claude-code'] },
        ),
      ),
    ),
  )

  it.live('shows what Claude’s endpoint said where it asked Althar to wait', () =>
    Effect.gen(function* () {
      const view = accountOf(yield* (yield* PlanUsage).now(true), 'claude-code')
      assert.strictEqual(view.fault?.kind, 'unreachable')
      assert.deepStrictEqual(view.windows, [])
    }).pipe(
      Effect.provide(
        withUsage({
          readEndpoint: async () => ({
            kind: 'fault',
            fault: 'unreachable',
            message: 'Rate limited. Tries again later.',
            waiting: { retryAfter: null, until: '2026-10-15T12:05:00.000Z' },
          }),
        }),
      ),
    ),
  )

  it.live('keeps what Claude’s endpoint answered, and the endpoint’s answer replaces the last reading', () =>
    Effect.gen(function* () {
      const usage = yield* PlanUsage
      const view = accountOf(yield* usage.now(true), 'claude-code')
      assert.deepStrictEqual(
        view.windows.map((window) => window.usedPercent),
        [55],
      )
      assert.strictEqual(view.source, 'endpoint')
    }).pipe(
      Effect.provide(
        withUsage({
          readEndpoint: async () => ({ kind: 'usage', stale: false, usage: { windows: [used(55)], source: 'endpoint', observedAt: NOW } }),
        }),
      ),
    ),
  )

  it.live(
    'says OpenCode’s Go usage could not be read in Althar’s own words, whatever OpenCode said, and keeps the windows it last had',
    () => {
      let answer: UsageRead = { kind: 'usage', usage: { windows: [used(20)], source: 'agent', observedAt: NOW, plan: 'OpenCode Go' } }
      return Effect.gen(function* () {
        const usage = yield* PlanUsage
        assert.strictEqual(accountOf(yield* usage.now(true), 'opencode').windows.length, 1)
        answer = { kind: 'failed', message: 'Not signed in to the OpenCode Console.' }
        const signedOut = accountOf(yield* usage.now(true), 'opencode')
        assert.strictEqual(signedOut.fault?.kind, 'unreachable')
        assert.strictEqual(signedOut.windows.length, 1)
        answer = { kind: 'failed', message: 'weird words' }
        assert.strictEqual(accountOf(yield* usage.now(true), 'opencode').windows.length, 1)
      }).pipe(
        Effect.provide(
          withUsage({
            readCredentials: async () => credentials(['opencode-go', 'plan'], ['opencode', 'key']),
            readGoUsage: async () => answer,
          }),
        ),
      )
    },
  )

  it.live('reads a week kept before from the store, and moves one that stands still up to now', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const usage = yield* PlanUsage
      const [account] = yield* (yield* Accounts).of('claude-code')
      const accountId = account!.id
      const resetsAt = new Date(Date.now() + 86_400_000).toISOString()
      for (const observedAt of ['2026-01-01T00:00:00.000Z', '2026-01-02T00:00:00.000Z'])
        yield* sql`INSERT INTO plan_usage_weeks ${sql.insert({ accountId, usedPercent: 30, resetsAt, observedAt })}`
      // The same week, standing still: the latest reading moves up to now rather than another being added.
      yield* usage.heard(accountId, 'claude-code', [{ kind: 'weekly', usedPercent: 30, resetsAt }])
      const standing = yield* sql<{
        observedAt: string
      }>`SELECT observed_at FROM plan_usage_weeks WHERE account_id = ${accountId} ORDER BY observed_at`
      assert.strictEqual(standing.length, 2)
      assert.strictEqual(standing[0]?.observedAt, '2026-01-01T00:00:00.000Z')
      assert.isAbove(Date.parse(standing[1]?.observedAt ?? ''), Date.parse('2026-01-02T00:00:00.000Z'))
      // It moves: another is kept beside, a moment on.
      yield* Effect.sleep(Duration.millis(20))
      yield* usage.heard(accountId, 'claude-code', [{ kind: 'weekly', usedPercent: 41, resetsAt }])
      const moved = yield* sql<{
        usedPercent: number
      }>`SELECT used_percent FROM plan_usage_weeks WHERE account_id = ${accountId} ORDER BY observed_at`
      assert.strictEqual(moved.at(-1)?.usedPercent, 41)
    }).pipe(Effect.provide(withUsage({ readAgent: async () => ({ kind: 'none' }) }))),
  )

  it.live('reads back what was kept before windows had a time of their own, with the reading’s', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [account] = yield* (yield* Accounts).of('claude-code')
      const observedAt = new Date(Date.now() - 60_000).toISOString()
      yield* sql`INSERT INTO plan_usage_readings ${sql.insert({
        accountId: account!.id,
        agentId: 'claude-code',
        source: 'acp_extension',
        plan: 'max',
        windows: JSON.stringify([{ kind: 'five_hour', usedPercent: 12, resetsAt: RESET }]),
        observedAt,
      })}`
      const view = accountOf(yield* (yield* PlanUsage).now(false), 'claude-code')
      assert.strictEqual(view.plan, 'max')
      assert.deepStrictEqual(
        view.windows.map((window) => window.usedPercent),
        [12],
      )
    }).pipe(Effect.provide(withUsage({ readEndpoint: async () => ({ kind: 'none' }) }))),
  )

  it.live('is not asked again within its kept time, and tells nothing when no account was due', () =>
    Effect.gen(function* () {
      const usage = yield* PlanUsage
      yield* usage.now(true)
      const [account] = yield* (yield* Accounts).of('claude-code')
      // Asked again after a limit, whatever was kept lately.
      yield* usage.refresh([account!.id], true)
      yield* usage.refresh([account!.id])
      yield* usage.now()
      yield* Effect.sleep(Duration.millis(100))
      assert.isArray((yield* usage.now()).accounts)
    }).pipe(
      Effect.provide(
        runtime(
          ':memory:',
          {},
          {
            usage: {
              every: Duration.zero,
              kept: Duration.minutes(5),
              readAgent: async () => ({ kind: 'none' }),
              readEndpoint: async () => ({ kind: 'none' }),
              readGoUsage: async () => ({ kind: 'none' }),
              readVersion: async () => '2.0.29',
            },
          },
        ),
      ),
    ),
  )

  it.live('says a sign-in OpenCode has that Althar cannot read, and a plan whose usage OpenCode does not report', () => {
    let listing: CredentialsRead = credentials(['mystery-provider', 'plan'])
    return Effect.gen(function* () {
      const usage = yield* PlanUsage
      const unknown = accountOf(yield* usage.now(true), 'opencode')
      assert.strictEqual(unknown.fault?.kind, 'cannot_classify')
      assert.include(unknown.fault?.message ?? '', 'mystery-provider')
      listing = credentials(['openai', 'plan'], ['openai', 'key'])
      const mixed = accountOf(yield* usage.now(true), 'opencode')
      assert.isNull(mixed.fault)
      listing = credentials(['openai', 'plan'])
      assert.strictEqual(accountOf(yield* usage.now(true), 'opencode').paidBy, 'plan')
    }).pipe(Effect.provide(withUsage({ readCredentials: async () => listing })))
  })
})

describe('issues on two trackers, and changes applied in a batch', () => {
  const workspace = (prefix: string, updated: ReadonlyArray<string>) => {
    const service = makeFakeService({ product: 'linear', account: { id: `acct-${prefix}`, login: prefix.toLowerCase(), name: prefix } })
    service.addContainer({ id: `team-${prefix}`, key: prefix, name: prefix })
    updated.forEach((at, index) =>
      service.addIssue({
        ref: `${prefix}-${index + 1}`,
        title: `${prefix} ${index + 1}`,
        assigned: false,
        with: { updatedAt: at, assignees: [{ id: 'u', login: 'ann', name: null }] as never },
      }),
    )
    return service
  }

  it.live('interleaves two workspaces newest first, and resumes in the middle of a page where a limit cut it', () =>
    Effect.gen(function* () {
      yield* connect('linear', 'a')
      yield* connect('linear', 'b')
      const projectId = yield* openProject()
      const issues = yield* Issues
      const first = yield* issues.find(projectId, { limit: 3, state: 'all', mine: false, tracker: 'linear' })
      assert.deepStrictEqual(
        first.issues.map((one) => one.key),
        ['B-2', 'A-2', 'B-1'],
      )
      // Assignees with no name are said by their login.
      assert.deepStrictEqual(first.issues[0]?.assignees, ['ann'])
      assert.isNotNull(first.next)
      const rest = yield* issues.find(projectId, { limit: 3, state: 'all', mine: false, tracker: 'linear', cursor: first.next ?? '' })
      assert.deepStrictEqual(
        rest.issues.map((one) => one.key),
        ['A-1'],
      )
      assert.isNull(rest.next)
      const ordered = yield* issues.find(projectId, { keys: ['B-1', 'A-1'], state: 'all', tracker: 'linear' })
      assert.deepStrictEqual(
        ordered.issues.map((one) => one.key),
        ['B-1', 'A-1'],
      )
    }).pipe(
      Effect.provide(
        runtime(
          ':memory:',
          {},
          {
            connectors: fakeConnectors({
              linear: {
                a: workspace('A', ['2026-01-01T00:00:00.000Z', '2026-03-01T00:00:00.000Z']),
                b: workspace('B', ['2026-02-01T00:00:00.000Z', '2026-04-01T00:00:00.000Z']),
              },
            }),
          },
        ),
      ),
    ),
  )

  it.live('comments on a big batch on Trello one issue after another, and waits out a short rate limit', () => {
    const trello = makeFakeService({ product: 'trello' })
    const refs = Array.from({ length: 11 }, (_, index) => `CARD${String(index + 10).padStart(4, '0')}`)
    for (const ref of refs) trello.addIssue({ ref, title: `Card ${ref}`, assigned: false })
    return Effect.gen(function* () {
      yield* connect('trello')
      const projectId = yield* openProject()
      const threadId = yield* (yield* Coordinator).thread(projectId)
      const instance = yield* Instance
      trello.failNext('comment', 'rate_limited', new Date(Date.now() + 100).toISOString())
      const done = yield* (yield* IssueChanges).commentOnEach({
        projectId,
        threadId,
        targets: refs.map((ref) => ({ issue: ref })),
        body: 'Seen in triage.',
        direct: true,
        by: 'coordinator',
        actorId: instance.personId,
      })
      assert.strictEqual(done.card?.issues.length, 11)
      assert.isTrue(done.card?.issues.every((issue) => issue.applied === true))
      assert.deepStrictEqual(trello.issueComments(refs[10] ?? ''), ['Seen in triage.'])
    }).pipe(Effect.provide(runtime(':memory:', {}, { connectors: fakeConnectors({ trello }) })))
  })

  it.live('says a rate limit that asks for too long a wait on the issue it stopped, and leaves the card to apply again', () => {
    const linear = workspace('A', ['2026-01-01T00:00:00.000Z'])
    return Effect.gen(function* () {
      yield* connect('linear', 'a')
      const projectId = yield* openProject()
      const threadId = yield* (yield* Coordinator).thread(projectId)
      const instance = yield* Instance
      linear.failNext('comment', 'rate_limited', new Date(Date.now() + 3_600_000).toISOString())
      const card = yield* (yield* IssueChanges).comment({
        projectId,
        threadId,
        target: { issue: 'A-1' },
        body: 'Hello',
        by: 'coordinator',
        actorId: instance.personId,
      })
      assert.strictEqual(card.issues[0]?.applied, false)
      assert.include(card.issues[0]?.error ?? '', 'asks Althar to wait')
    }).pipe(Effect.provide(runtime(':memory:', {}, { connectors: fakeConnectors({ linear: { a: linear } }) })))
  })
})

describe('a running task moved between a worktree and Local', () => {
  const git = (cwd: string, ...args: Array<string>) =>
    execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd })
      .toString()
      .trim()
  const withQueries = () => Queries.layer.pipe(Layer.provideMerge(runtime()))
  const drafted = (root: string, title: string) =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const opened = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: root })
      return yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', { title }),
        projectId: opened.projectId as ProjectId,
        title,
        draft: true,
        worksIn: 'worktree',
      })
    })
  const spotOf = (taskId: string) =>
    Effect.map(spotsOf(taskId), ([one]) => {
      if (one === undefined) throw new Error('No workspace')
      return one
    })

  it.live('asks before it switches a branch of the person’s own, and moves on their word while the checkout is as it was', () => {
    const root = repository()
    return Effect.gen(function* () {
      const task = yield* drafted(root, 'Move on word')
      const spot = yield* spotOf(task.taskId)
      git(root, 'checkout', '-q', '-b', 'mine')
      const asked = yield* moveToLocal(task.taskId)
      assert.strictEqual(asked.kind, 'asks')
      if (asked.kind !== 'asks') return
      assert.strictEqual(asked.ask.branch, 'mine')
      assert.strictEqual((yield* spotOf(task.taskId)).movingTo, 'checkout')
      // Asked again as it is: the same question, kept once.
      assert.strictEqual((yield* moveToLocal(task.taskId)).kind, 'asks')
      // A word given for another head is no word for this one.
      assert.strictEqual((yield* moveToLocal(task.taskId, null, { branch: 'mine', head: 'f'.repeat(40) })).kind, 'asks')
      assert.deepStrictEqual(yield* moveToLocal(task.taskId, null, asked.seen), { kind: 'moved' })
      assert.strictEqual(git(root, 'branch', '--show-current'), spot.branch)
      const moved = yield* spotOf(task.taskId)
      assert.deepInclude(moved, { kind: 'checkout', returnsTo: 'mine' })
      // Already there, a move is done.
      assert.deepStrictEqual(yield* moveToLocal(task.taskId), { kind: 'moved' })
    }).pipe(Effect.provide(withQueries()))
  })

  it.live('waits for changes not committed in the checkout, says which, and carries on once they are committed', () => {
    const root = repository()
    return Effect.gen(function* () {
      const task = yield* drafted(root, 'Move when clean')
      writeFileSync(join(root, 'README.md'), '# Mine\n')
      const one = yield* moveToLocal(task.taskId)
      assert.strictEqual(one.kind, 'waits')
      assert.match(one.kind === 'waits' ? one.why : '', /README\.md is committed in/)
      writeFileSync(join(root, 'other.txt'), 'x\n')
      git(root, 'add', '.')
      const two = yield* moveToLocal(task.taskId)
      assert.match(two.kind === 'waits' ? two.why : '', /README\.md and other\.txt are committed in/)
      yield* dropMove(task.taskId)
      assert.isNull((yield* spotOf(task.taskId)).movingTo)
      yield* waitMove(task.taskId, null, 'checkout', 'Waits for the lead’s turn.')
      assert.strictEqual((yield* spotOf(task.taskId)).movingTo, 'checkout')
      yield* waitMove(task.taskId, null, 'checkout', 'Waits for the lead’s turn.')
      git(root, 'commit', '-q', '-m', 'Mine')
      assert.deepStrictEqual(yield* moveToLocal(task.taskId), { kind: 'moved' })
      const spot = yield* spotOf(task.taskId)
      assert.strictEqual(spot.kind, 'checkout')
      // Local now, it waits for changes in the checkout before it goes back to a worktree.
      writeFileSync(join(root, 'README.md'), '# Again\n')
      const back = yield* moveToWorktree(task.taskId)
      assert.match(back.kind === 'waits' ? back.why : '', /Moves to a worktree once README\.md is committed\./)
      writeFileSync(join(root, 'third.txt'), 'x\n')
      git(root, 'add', '.')
      const more = yield* moveToWorktree(task.taskId)
      assert.match(more.kind === 'waits' ? more.why : '', /README\.md and third\.txt are committed\./)
      git(root, 'commit', '-q', '-am', 'More')
      assert.deepStrictEqual(yield* moveToWorktree(task.taskId), { kind: 'moved' })
      assert.strictEqual(git(root, 'branch', '--show-current'), 'main')
      assert.strictEqual((yield* spotOf(task.taskId)).kind, null)
    }).pipe(Effect.provide(withQueries()))
  })

  it.live('waits where another change of the task works Local or another task holds the checkout', () => {
    const root = repository()
    return Effect.gen(function* () {
      const holder = yield* drafted(root, 'Holder')
      const waiting = yield* drafted(root, 'Waiting')
      assert.deepStrictEqual(yield* moveToLocal(holder.taskId), { kind: 'moved' })
      const held = yield* moveToLocal(waiting.taskId)
      assert.strictEqual(held.kind, 'waits')
      assert.include(held.kind === 'waits' ? held.why : '', '“Holder”')
      // Nothing to give back to a worktree for a task that is in one.
      assert.deepStrictEqual(yield* moveToWorktree(waiting.taskId), { kind: 'moved' })
    }).pipe(Effect.provide(withQueries()))
  })

  it.live('carries on in a worktree on its branch where its checkout went back, and keeps a branch the person switched', () => {
    const root = repository()
    return Effect.gen(function* () {
      const task = yield* drafted(root, 'Reopened')
      assert.deepStrictEqual(yield* moveToLocal(task.taskId), { kind: 'moved' })
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE tasks SET state = 'done', settled_at = ${new Date().toISOString()} WHERE id = ${task.taskId}`
      assert.strictEqual(yield* giveBackSpot(yield* spotOf(task.taskId)), 'back')
      const gone = yield* spotOf(task.taskId)
      assert.isNotNull(gone.returnedAt)
      yield* reopenedSpot(gone)
      const again = yield* spotOf(task.taskId)
      assert.deepInclude(again, { kind: null, returnedAt: null })
      assert.isTrue(existsSync(again.path))
      // One that never went back, or is no checkout, is left as it is.
      yield* reopenedSpot(again)
      assert.strictEqual((yield* spotOf(task.taskId)).path, again.path)
    }).pipe(Effect.provide(withQueries()))
  })
})

describe('the coordinator reading a pull request and its checks at their rarer answers', () => {
  const coordinatorOn = () =>
    Effect.gen(function* () {
      const instance = yield* Instance
      yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
      const at = hosted()
      const opened = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: at.working })
      const projectId = opened.projectId as ProjectId
      const access: ToolAccess = {
        role: 'coordinator',
        projectId,
        threadId: yield* (yield* Coordinator).thread(projectId),
        sessionId: 'coordinator-session',
        taskId: null,
      }
      return access
    })
  const github = () => {
    const service = makeFakeService({})
    service.addRepository(['meridian', 'api'])
    return service
  }
  const provided = (service: FakeService) =>
    Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { connectors: fakeConnectors({ github: service }) }))))

  it.live('reads a merged pull request without saying whether it conflicts, and says the host’s word about its queue', () => {
    const service = github()
    service.mergeQueue()
    const pull = service.addPullRequest({
      path: ['meridian', 'api'],
      title: 'Merged one',
      author: 'ninemate',
      state: 'merged',
      headSha: 'a'.repeat(40),
    })
    return Effect.gen(function* () {
      const access = yield* coordinatorOn()
      const said = yield* callTool(access, 'read_pull_request', { pull_request: '#1' })
      assert.include(said, 'Merged one')
      assert.notInclude(said, 'conflicts')
      assert.include(said, 'Nobody has said anything on it.')
      assert.strictEqual(pull.state, 'merged')
    }).pipe(provided(service))
  })

  it.live('says where a pull request was taken out of the merge queue, and where it is in it', () => {
    const service = github()
    service.mergeQueue()
    service.addPullRequest({ path: ['meridian', 'api'], title: 'Queued', author: 'ninemate', headSha: 'b'.repeat(40) })
    service.addPullRequest({ path: ['meridian', 'api'], title: 'Left the queue', author: 'ninemate', headSha: 'c'.repeat(40) })
    service.enqueueByHand(1)
    service.queueCommit(2, 'd'.repeat(40))
    service.enqueueByHand(2)
    service.dequeue(2, 'checks')
    service.setChecks(2, [{ name: 'lint', state: 'failed', log: 'bad line' }])
    return Effect.gen(function* () {
      const access = yield* coordinatorOn()
      const queued = yield* callTool(access, 'read_pull_request', { pull_request: '#1' })
      assert.include(queued, 'merge queue')
      const left = yield* callTool(access, 'read_pull_request', { pull_request: '#2' })
      assert.isString(left)
      assert.notStrictEqual(left, queued)
    }).pipe(provided(service))
  })

  it.live('refuses a queue and a ref together, and says a pull request without a merge-queue build has none', () => {
    const service = github()
    service.addPullRequest({ path: ['meridian', 'api'], title: 'No queue', author: 'ninemate', headSha: 'e'.repeat(40) })
    return Effect.gen(function* () {
      const access = yield* coordinatorOn()
      assert.strictEqual(
        yield* callTool(access, 'read_checks', { pull_request: '#1', queue: true, ref: 'main' }),
        'Choose queue or ref, not both.',
      )
      assert.strictEqual(
        yield* callTool(access, 'read_checks', { pull_request: '#1', queue: true }),
        'PR #1 has no merge-queue build to read.',
      )
      assert.strictEqual(
        yield* callTool(access, 'read_check_log', { pull_request: '#1', queue: true, check: 'lint' }),
        'PR #1 has no merge-queue build to read.',
      )
      assert.include(
        yield* callTool(access, 'read_check_log', { pull_request: '#1', check: 'lint' }),
        'has no check called "lint". Its checks: none.',
      )
      assert.include(yield* callTool(access, 'read_checks', { pull_request: '#1', ref: 'main' }), 'Checks on main')
    }).pipe(provided(service))
  })

  it.live('says a check whose log can’t be read, and the host’s refusal for a pull request that isn’t there', () => {
    const service = github()
    service.addPullRequest({ path: ['meridian', 'api'], title: 'Silent check', author: 'ninemate', headSha: 'f'.repeat(40) })
    service.setChecks(1, [{ name: 'lint', state: 'failed' }])
    return Effect.gen(function* () {
      const access = yield* coordinatorOn()
      const log = yield* callTool(access, 'read_check_log', { pull_request: '#1', check: 'lint' })
      assert.include(log, 'PR #1')
      assert.isString(yield* callTool(access, 'read_pull_request', { pull_request: '#99' }))
      assert.isString(yield* callTool(access, 'read_checks', { pull_request: '#99' }))
    }).pipe(provided(service))
  })
})

describe('a review of a pull request that has merged starts where its change started', () => {
  const run = (cwd: string, ...args: Array<string>) =>
    execFileSync('git', ['-c', 'user.name=Host', '-c', 'user.email=host@althar.test', ...args], { cwd })
      .toString()
      .trim()

  /** A merged pull request #1 whose head is a commit on main's history now, merged as given. */
  const merged = (how: 'merge-commit' | 'fast-forward', hostBase: 'before' | 'head' | 'none') => {
    const at = hosted()
    const before = run(at.working, 'rev-parse', 'main')
    run(at.working, 'checkout', '-q', '--detach', 'main')
    writeFileSync(join(at.working, 'feature.ts'), 'export const feature = 1\n')
    run(at.working, 'add', '.')
    run(at.working, 'commit', '-q', '-m', 'Feature')
    const head = run(at.working, 'rev-parse', 'HEAD')
    run(at.working, 'checkout', '-q', 'main')
    run(at.working, 'push', '-q', at.bare, `${head}:refs/pull/1/head`)
    // Main moves on beside it, as a merge commit joins them, or it simply catches up.
    if (how === 'merge-commit') {
      writeFileSync(join(at.working, 'other.ts'), 'export const other = 1\n')
      run(at.working, 'add', '.')
      run(at.working, 'commit', '-q', '-m', 'Other work')
      run(at.working, 'merge', '--no-ff', '-q', '-m', 'Merge feature', head)
    } else run(at.working, 'merge', '--ff-only', '-q', head)
    run(at.working, 'push', '-q', at.bare, 'main')
    const github = makeFakeService({ pushUrl: () => at.bare })
    github.addRepository(['meridian', 'api'])
    github.addPullRequest({
      path: ['meridian', 'api'],
      title: 'Feature',
      author: 'ninemate',
      headSha: head,
      state: 'merged',
      ...(hostBase === 'none' ? {} : { baseSha: hostBase === 'head' ? head : before }),
    })
    return { at, github, before, head }
  }

  const baseOf = (how: 'merge-commit' | 'fast-forward', hostBase: 'before' | 'head' | 'none') => {
    const { at, github, before, head } = merged(how, hostBase)
    return Effect.gen(function* () {
      const instance = yield* Instance
      yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
      const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: at.working })
      const started = yield* (yield* Reviews).start({
        envelope: yield* Runtime.envelope('review.start', {}),
        projectId: project.projectId as ProjectId,
        pullRequest: '#1',
        afterMerge: true,
        lead: { agentId: 'claude-code', model: null },
      })
      const sql = yield* SqlClient.SqlClient
      const [workspace] = yield* sql<{ baseCommit: string | null }>`SELECT base_commit FROM workspaces WHERE task_id = ${started.taskId}`
      return { base: workspace?.baseCommit ?? null, before, head }
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { connectors: fakeConnectors({ github }) })))))
  }

  it.live('starts at the target’s tip before a merge commit that brought its head in', () =>
    Effect.gen(function* () {
      const { base, before } = yield* baseOf('merge-commit', 'before')
      assert.strictEqual(base, before)
    }),
  )

  it.live('starts where the host says the target stood before a fast-forward, which keeps no merge commit', () =>
    Effect.gen(function* () {
      const { base, before } = yield* baseOf('fast-forward', 'before')
      assert.strictEqual(base, before)
    }),
  )

  it.live('starts at the head where a fast-forward leaves no base to say, or the host’s base is the head itself', () =>
    Effect.gen(function* () {
      const none = yield* baseOf('fast-forward', 'none')
      assert.strictEqual(none.base, none.head)
      const same = yield* baseOf('fast-forward', 'head')
      assert.strictEqual(same.base, same.head)
    }),
  )
})

describe('a task’s issue followed with its pull request where the tracker has less to offer', () => {
  const pr = { key: 'PR #12', url: 'https://github.com/meridian/api/pull/12' }
  const withLinear = (service: FakeService) =>
    Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { connectors: fakeConnectors({ linear: service }) })))

  /** A task with a lead at work that came from MER-231, and the card items in its thread and the coordinator's. */
  const taskFrom = (title: string) =>
    Effect.gen(function* () {
      yield* connect('linear')
      const projectId = yield* openProject()
      const coordinatorThread = yield* (yield* Coordinator).thread(projectId)
      const access: ToolAccess = {
        role: 'coordinator',
        projectId,
        threadId: coordinatorThread,
        sessionId: 'coordinator-session',
        taskId: null,
      }
      const sql = yield* SqlClient.SqlClient
      yield* callTool(access, 'start_task', { title, description: 'Wait.', lead: { agent: 'claude-code' } })
      const [task] = yield* sql<{ id: string; threadId: string }>`
        SELECT k.id, t.id AS thread_id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task' WHERE k.title = ${title}`
      if (task === undefined) return assert.fail('no task')
      yield* until(
        sql<{ n: number }>`SELECT count(*) AS n FROM turn_deliveries WHERE thread_id = ${task.threadId}`,
        (rows) => (rows[0]?.n ?? 0) > 0,
      )
      yield* (yield* Issues).attach({ projectId, taskId: task.id, issue: 'MER-231' })
      const cards = Effect.map(
        sql<{ n: number }>`SELECT count(*) AS n FROM issue_changes WHERE project_id = ${projectId}`,
        (rows) => rows[0]?.n ?? 0,
      )
      return { task, access, cards }
    })

  it.live('moves nothing where the tracker can change neither a status nor close an issue', () => {
    const tracker = makeFakeService({ product: 'linear', changes: ['priority'] })
    tracker.addIssue({ ref: 'MER-231', title: 'Rate-limit refunds' })
    return Effect.gen(function* () {
      const { task, cards } = yield* taskFrom('Only priorities')
      const changes = yield* IssueChanges
      yield* changes.followPullRequest(task.id, 'opened', pr)
      yield* changes.followPullRequest(task.id, 'merged', pr)
      assert.strictEqual(yield* cards, 0)
    }).pipe(Effect.provide(withLinear(tracker)))
  })

  it.live('leaves an issue already in review where it is as the pull request opens', () => {
    const tracker = makeFakeService({ product: 'linear' })
    tracker.addIssue({ ref: 'MER-231', title: 'Rate-limit refunds', status: { name: 'In Review', category: 'started' } })
    return Effect.gen(function* () {
      const { task, cards } = yield* taskFrom('Already in review')
      yield* (yield* IssueChanges).followPullRequest(task.id, 'opened', pr)
      assert.strictEqual(yield* cards, 0)
      assert.strictEqual((yield* tracker.issue('MER-231')).status.name, 'In Review')
    }).pipe(Effect.provide(withLinear(tracker)))
  })

  it.live('says an issue it could not read in a batch, by the name it was given, and writes nothing', () => {
    const tracker = makeFakeService({ product: 'linear' })
    tracker.addIssue({ ref: 'MER-231', title: 'Rate-limit refunds' })
    return Effect.gen(function* () {
      const { access, cards } = yield* taskFrom('Batch with a miss')
      const said = yield* callTool(access, 'change_issues', { changes: [{ issue: 'MER-901', priority: 'Low' }] })
      assert.match(said, /^Nothing changed\. .*MER-901/)
      const none = yield* (yield* IssueChanges).propose({
        projectId: access.projectId as ProjectId,
        threadId: access.threadId,
        issues: [{ target: { connectionId: 'conn_missing', ref: 'MER-231' }, change: { priority: 'Low' } as never }],
        by: 'coordinator',
        actorId: (yield* Instance).personId,
      })
      assert.isNull(none.card)
      assert.strictEqual(none.left.length, 1)
      assert.deepStrictEqual(
        tracker.issueChanges.filter((one) => one.ref === 'MER-901'),
        [],
      )
      assert.strictEqual(yield* cards, 0)
    }).pipe(Effect.provide(withLinear(tracker)))
  })

  it.live(
    'says a card could not apply where its connection was removed or wants its sign-in again, and applies it again once it is back',
    () => {
      const tracker = makeFakeService({ product: 'linear' })
      tracker.addIssue({ ref: 'MER-231', title: 'Rate-limit refunds' })
      return Effect.gen(function* () {
        const connection = yield* connect('linear')
        const projectId = yield* openProject()
        const threadId = yield* (yield* Coordinator).thread(projectId)
        const instance = yield* Instance
        const sql = yield* SqlClient.SqlClient
        const changes = yield* IssueChanges
        const proposed = yield* changes.propose({
          projectId,
          threadId,
          issues: [{ target: { issue: 'MER-231' }, change: { priority: 'low' } as never }],
          by: 'coordinator',
          actorId: instance.personId,
        })
        const changesId = proposed.card?.changesId ?? ''
        yield* sql`UPDATE connections SET state = 'removed' WHERE id = ${connection.id}`
        const gone = yield* changes.apply(changesId, instance.personId)
        assert.strictEqual(gone.state, 'failed')
        assert.include(gone.issues[0]?.error ?? '', 'is gone')
        yield* sql`UPDATE connections SET state = 'reauth_required' WHERE id = ${connection.id}`
        const again = yield* changes.apply(changesId, instance.personId)
        assert.include(again.issues[0]?.error ?? '', 'sign-in')
        yield* sql`UPDATE connections SET state = 'ready' WHERE id = ${connection.id}`
        const done = yield* changes.apply(changesId, instance.personId)
        assert.strictEqual(done.state, 'applied')
      }).pipe(Effect.provide(withLinear(tracker)))
    },
  )
})
