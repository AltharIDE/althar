import { execFileSync } from 'node:child_process'
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, join } from 'node:path'

import { randomBytes } from 'node:crypto'

import { Ids, newId, type ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Fiber } from 'effect'
import { SqlClient } from 'effect/sql'

import { snapshotColumns } from '../../../src/store/records/linkSnapshots'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { Instance } from '../../../src/store/instance/instance'
import { MergeReviews } from '../../../src/workflow/reviews/mergeReviews'
import { Projects } from '../../../src/workspace/projects/projects'
import { Questions } from '../../../src/policy/permissions/questions'
import { timestamp } from '../../../src/store/records/records'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { setUpOf, Setups } from '../../../src/workspace/launches/setups'
import { callTool, copiedAs, items, repository, runtime, until } from '../../support/support'
import { copyInto } from '../../../src/workspace/launches/fromCheckout'
import {
  copyablePath,
  failedSetUp,
  lastLinesOf,
  lineOf,
  type SetUp,
  setupOf,
  shellFor,
  shownOf,
  toldOf,
} from '../../../src/workspace/launches/setups'

/*
 * The edges of a repository's setup: which files it may copy and why one is
 * left, how its commands are tidied and run, what it prints at the end, and
 * what a lead is told of how it went, here and on a worker.
 */

const folder = () => realpathSync(mkdtempSync(join(tmpdir(), 'althar-setup-edges-')))
const at = '2026-11-20T10:00:00.000Z'
const ran = (more: Partial<SetUp> = {}): SetUp => ({ at, command: 'bun install', code: 0, timedOut: false, last: null, ...more })

describe('the files a setup copies', () => {
  it('names a file from the repository’s root, tidied, and nothing outside it or in .git', () => {
    assert.strictEqual(copyablePath(' .env '), '.env')
    assert.strictEqual(copyablePath('config\\local.json'), 'config/local.json')
    assert.strictEqual(copyablePath('./a/../b/'), 'b')
    assert.isNull(copyablePath(''))
    assert.isNull(copyablePath('.'))
    assert.isNull(copyablePath('/etc/passwd'))
    assert.isNull(copyablePath('C:secrets'))
    assert.isNull(copyablePath('../outside'))
    assert.isNull(copyablePath('.git/config'))
  })

  it.live('says a file wasn’t copied where the person has no checkout of the repository on this computer', () =>
    Effect.gen(function* () {
      const worktree = folder()
      const none = yield* copyInto(null, worktree, ['.env'])
      assert.deepStrictEqual(none.missing, ['.env'])
      assert.deepStrictEqual(none.said, ['Not copied, with no checkout of the repository on this computer: .env'])
      const gone = yield* copyInto(join(worktree, 'not-there'), worktree, ['.env', 'other'])
      assert.deepStrictEqual(gone.missing, ['.env', 'other'])
      rmSync(worktree, { recursive: true, force: true })
    }),
  )

  it.live('leaves a file the checkout doesn’t have, and one that leads outside the checkout', () =>
    Effect.gen(function* () {
      const checkout = folder()
      const worktree = folder()
      const elsewhere = folder()
      writeFileSync(join(elsewhere, 'secret'), 'x')
      symlinkSync(join(elsewhere, 'secret'), join(checkout, 'link'))
      const result = yield* copyInto(checkout, worktree, ['absent.env', 'link'])
      assert.deepStrictEqual(result.missing, ['absent.env', 'link'])
      assert.deepStrictEqual(result.said, ['Not in the checkout: absent.env', 'Not copied, as it leads outside the checkout: link'])
      assert.isFalse(existsSync(join(worktree, 'link')))
      for (const one of [checkout, worktree, elsewhere]) rmSync(one, { recursive: true, force: true })
    }),
  )

  it.live('copies what the worktree lacks, nested folders included, and never over or through what it has', () =>
    Effect.gen(function* () {
      const checkout = folder()
      const worktree = folder()
      const elsewhere = folder()
      writeFileSync(join(checkout, '.env'), 'API_KEY=local\n')
      mkdirSync(join(checkout, 'config', 'deep'), { recursive: true })
      writeFileSync(join(checkout, 'config', 'deep', 'a.json'), '{}')
      writeFileSync(join(checkout, 'kept'), 'from the checkout')
      writeFileSync(join(worktree, 'kept'), 'the worktree’s own')
      writeFileSync(join(checkout, 'through'), 'x')
      symlinkSync(elsewhere, join(worktree, 'through'))
      const result = yield* copyInto(checkout, worktree, ['.env', 'config', 'kept', 'through'])
      assert.deepStrictEqual(result.said, [
        `${copiedAs} .env`,
        `${copiedAs} config`,
        'Already there: kept',
        "Not copied, as it leads outside the task's folder: through",
      ])
      assert.deepStrictEqual(result.missing, ['through'])
      assert.strictEqual(readFileSync(join(worktree, '.env'), 'utf8'), 'API_KEY=local\n')
      assert.isTrue(existsSync(join(worktree, 'config', 'deep', 'a.json')))
      assert.strictEqual(readFileSync(join(worktree, 'kept'), 'utf8'), 'the worktree’s own')
      for (const one of [checkout, worktree, elsewhere]) rmSync(one, { recursive: true, force: true })
    }),
  )

  it.live('leaves a file where the worktree’s folder is gone, or can’t be written into', () =>
    Effect.gen(function* () {
      const checkout = folder()
      const worktree = folder()
      writeFileSync(join(checkout, '.env'), 'x')
      const missingTree = yield* copyInto(checkout, join(worktree, 'gone'), ['.env'])
      assert.deepStrictEqual(missingTree.said, ["Not copied, as it leads outside the task's folder: .env"])
      chmodSync(worktree, 0o500)
      const blocked = yield* copyInto(checkout, worktree, ['.env'])
      chmodSync(worktree, 0o700)
      // Windows has no folder modes to refuse a write by, and root writes through them.
      if (process.platform !== 'win32' && process.getuid?.() !== 0) assert.deepStrictEqual(blocked.said, ["Couldn't copy .env"])
      for (const one of [checkout, worktree]) rmSync(one, { recursive: true, force: true })
    }),
  )
})

describe('a setup as it is given', () => {
  it('drops blank lines and repeats, and keeps files, commands and teardown in order', () => {
    assert.deepStrictEqual(
      setupOf({ copy: [' .env ', '', '.env', './.env/', 'a\\b'], commands: ['  bun install ', '   ', 'bun run build'] }),
      {
        copy: ['.env', 'a/b'],
        commands: ['bun install', 'bun run build'],
        teardown: [],
      },
    )
    assert.deepStrictEqual(setupOf({ copy: [], commands: ['make up'], teardown: [' make down ', '', 'docker compose down -v'] }), {
      copy: [],
      commands: ['make up'],
      teardown: ['make down', 'docker compose down -v'],
    })
  })

  it('refuses a teardown that tears down, deletes or publishes what reaches past this computer, naming each', () => {
    assert.deepStrictEqual(
      setupOf({ copy: [], commands: [], teardown: ['docker compose down', 'terraform -chdir=infra destroy -auto-approve', 'npm publish'] }),
      {
        refused:
          'A teardown undoes only what the setup made on this computer, as it runs with nobody asked; tearing down, deleting or publishing what reaches past it always asks: terraform -chdir=infra destroy -auto-approve; npm publish.',
      },
    )
  })

  it('refuses a file outside the repository, naming each', () => {
    assert.deepStrictEqual(setupOf({ copy: ['.env', '../x', '/y', '.git/hooks'], commands: [] }), {
      refused: "Name each file to copy from the repository's root, inside it and not in .git: ../x, /y, .git/hooks.",
    })
  })

  it('refuses more than twenty commands, or one over two thousand characters, and takes the limits themselves', () => {
    const refused = {
      refused: "Give at most 20 commands, each under 2000 characters: put a longer one in a script of the repository's.",
    }
    assert.deepStrictEqual(setupOf({ copy: [], commands: Array.from({ length: 21 }, (_, n) => `echo ${n}`) }), refused)
    assert.deepStrictEqual(setupOf({ copy: [], commands: ['x'.repeat(2001)] }), refused)
    // A teardown's lines have the same limits.
    assert.deepStrictEqual(setupOf({ copy: [], commands: [], teardown: Array.from({ length: 21 }, (_, n) => `echo ${n}`) }), refused)
    const edge = { copy: [], commands: [...Array.from({ length: 19 }, () => 'true'), 'x'.repeat(2000)] }
    assert.deepStrictEqual(setupOf(edge), { copy: [], commands: edge.commands, teardown: [] })
  })

  it('shows its commands a line each, or the files it copies where it runs none', () => {
    assert.strictEqual(shownOf({ copy: ['.env'], commands: ['a', 'b'] }), 'a\nb')
    assert.strictEqual(shownOf({ copy: ['.env', 'cfg'], commands: [] }), 'Copy .env, cfg')
  })

  it('runs each command in its own subshell that stops the rest, and in parentheses on Windows', () => {
    assert.strictEqual(lineOf(['a', 'b'], 'linux'), '(\na\n) || exit $?\n(\nb\n) || exit $?')
    assert.strictEqual(lineOf(['a', 'b'], 'win32'), '(a) && (b)')
  })

  it('failed when something ran and didn’t end with 0, or a file it copies couldn’t be', () => {
    assert.isFalse(failedSetUp(ran()))
    assert.isFalse(failedSetUp(ran({ command: null, code: 1, missing: ['.env'] })))
    assert.isTrue(failedSetUp(ran({ code: 2 })))
    assert.isTrue(failedSetUp(ran({ code: null })))
    assert.isTrue(failedSetUp(ran({ missing: ['.env'] })))
    assert.isFalse(failedSetUp(ran({ missing: [] })))
  })
})

describe('how a setup’s line runs', () => {
  it('goes to cmd on Windows, and to the person’s own POSIX shell where it is one', () => {
    assert.deepStrictEqual(shellFor('echo hi', 'win32', '/bin/zsh'), {
      command: 'cmd.exe',
      args: ['/d', '/s', '/c', '"(echo hi) 2>&1"'],
      verbatim: true,
    })
    assert.strictEqual(shellFor('x', 'linux', '/usr/bin/bash').command, '/usr/bin/bash')
    assert.deepStrictEqual(shellFor('x', 'darwin', '/bin/zsh').args, ['-i', '-l', '-c', 'exec 2>&1\nset +m\n(\nx\n)'])
  })

  it('gives way to zsh on a Mac and sh elsewhere where the shell isn’t a POSIX one, or isn’t a path', () => {
    assert.strictEqual(shellFor('x', 'darwin', '/usr/local/bin/fish').command, '/bin/zsh')
    assert.strictEqual(shellFor('x', 'linux', '/usr/local/bin/fish').command, '/bin/sh')
    assert.strictEqual(shellFor('x', 'linux', 'bash').command, '/bin/sh')
    assert.strictEqual(shellFor('x', 'darwin', undefined).command, '/bin/zsh')
    assert.strictEqual(shellFor('x', 'linux', undefined).command, '/bin/sh')
  })
})

describe('the end of what a setup printed', () => {
  it('drops colours, the lines a progress bar rewrote and the blank lines at the end', () => {
    assert.strictEqual(lastLinesOf('\u001b[31mred\u001b[0m\nprogress 10%\rprogress 100%   \ndone\n\n  \n'), 'red\nprogress 100%\ndone')
    assert.strictEqual(lastLinesOf(''), '')
  })

  it('keeps the last twenty lines, and at most four thousand characters of them, marked as cut', () => {
    const many = Array.from({ length: 30 }, (_, n) => `line ${n + 1}`).join('\n')
    const last = lastLinesOf(many).split('\n')
    assert.strictEqual(last.length, 20)
    assert.strictEqual(last[0], 'line 11')
    const long = lastLinesOf(`${'a'.repeat(5000)}END`)
    assert.strictEqual(long.length, 4001)
    assert.isTrue(long.startsWith('…a'))
    assert.isTrue(long.endsWith('END'))
  })

  it('leaves out what looks like a credential, coloured or cut through', () => {
    assert.strictEqual(lastLinesOf('DB_\u001b[31mPASSWORD=made-up\u001b[0m\nready'), 'DB_PASSWORD=[REDACTED]\nready')
    assert.isTrue(lastLinesOf(`PASSWORD=made-up${'a'.repeat(5000)}\nready`).endsWith('PASSWORD=[REDACTED]\nready'))
  })
})

describe('what a lead is told of its setup', () => {
  const one = (more: Partial<Parameters<typeof toldOf>[0][number]> = {}) => ({
    name: 'web',
    setUp: ran(),
    recorded: false,
    checkout: null,
    ...more,
  })

  it('asks for one where none is recorded, naming where to copy from, and each repository where there are several', () => {
    const said = toldOf([one({ checkout: '/Users/p/web' }), one({ name: 'api', setUp: ran({ command: null, code: null }) })], true)
    assert.include(said, "When web's worktree was made, Althar set it up with `bun install`, and that went through")
    assert.include(said, "No setup is recorded for web yet, so get web's worktree ready")
    assert.include(said, "the person's checkout at /Users/p/web")
    assert.include(said, "No setup is recorded for api yet, so get api's worktree ready")
    assert.include(said, "from the person's checkout, such as")
    assert.notInclude(said, 'When api')
  })

  it('says nothing more of a recorded setup that went through', () => {
    assert.strictEqual(
      toldOf([one({ recorded: true })], false),
      "When the worktree was made, Althar set it up with the repository's recorded setup, and that went through: what it installs and copies is there, so don't run it again.",
    )
  })

  it('says how a recorded setup failed, and who may replace it', () => {
    const failed = one({ recorded: true, setUp: ran({ code: 3, last: 'boom' }) })
    const lead = toldOf([failed], false)
    assert.include(lead, 'and it failed with exit code 3. What it did, and the end of what it printed:\n```\nboom\n```')
    assert.include(lead, 'it replaces the one that failed, for every later task')
    const person = toldOf([{ ...failed, byPerson: true }], false)
    assert.include(person, 'The person edited this setup themselves, so Althar asks them before record_setup replaces it')
  })

  it('says a setup that timed out, never finished, or couldn’t copy a file, each as it did', () => {
    assert.include(toldOf([one({ setUp: ran({ code: null, timedOut: true }) })], false), 'it ran out of time and was stopped.')
    assert.include(toldOf([one({ setUp: ran({ code: null }) })], false), "it didn't finish.")
    assert.include(
      toldOf([one({ setUp: ran({ code: 1, missing: ['.env', 'cfg'] }) })], false),
      "it failed with exit code 1, and couldn't copy `.env`, `cfg`",
    )
    assert.include(toldOf([one({ setUp: ran({ missing: ['.env'] }) })], false), "and it couldn't copy `.env`.")
  })

  it('tells a lead on a worker to get it ready there, by name, and to record it for every worker', () => {
    const said = toldOf(
      [
        one({ worker: 'runner-1', setUp: ran({ command: null, code: null }), name: 'web' }),
        one({ worker: 'runner-1', name: 'api', setUp: ran({ code: 2, timedOut: true, last: 'no space' }) }),
        one({ worker: 'runner-1', name: 'docs' }),
      ],
      true,
    )
    assert.include(said, "No setup ran in web's worktree on runner-1. Get it ready to work in before anything else.")
    assert.include(said, "it's kept as web's setup for workers")
    assert.include(said, "api's worktree on runner-1 was made, it was set up with `bun install`, and it ran out of time")
    assert.include(said, 'no space')
    assert.include(said, "When docs's worktree on runner-1 was made, it was set up with `bun install`, and that went through")
  })
})

/** A project, its coordinator's session and a task's lead's, each with a way to start a live turn as news. */
const opened = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const projects = yield* Projects
  const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
  const projectId = project.projectId as ProjectId
  const coordinatorThread = yield* (yield* Coordinator).thread(project.projectId)
  const task = yield* projects.createTask({
    envelope: yield* Runtime.envelope('task.create', { title: 'Settings edges' }),
    projectId,
    title: 'Settings edges',
  })
  const sessionOf = (threadId: string) =>
    Effect.gen(function* () {
      const id = yield* newId(Ids.providerSession)
      yield* sql`INSERT INTO provider_sessions ${sql.insert({ id, projectId, threadId, agentId: 'codex', state: 'active', startedAt: yield* timestamp })}`
      return id
    })
  const coordinator: ToolAccess = {
    role: 'coordinator',
    projectId,
    threadId: coordinatorThread,
    taskId: null,
    sessionId: yield* sessionOf(coordinatorThread),
  }
  const lead: ToolAccess = {
    role: 'lead',
    projectId,
    threadId: task.threadId,
    taskId: task.taskId,
    sessionId: yield* sessionOf(task.threadId),
  }
  const turn = (access: ToolAccess, body: string) =>
    Effect.gen(function* () {
      yield* sql`UPDATE turn_deliveries SET state = 'completed', ended_at = ${yield* timestamp} WHERE thread_id = ${access.threadId} AND state = 'delivered'`
      const accepted = yield* (yield* Sessions).send({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId: access.threadId,
        body,
        sender: { kind: 'socket' },
        origin: 'news',
      })
      const turnId = yield* newId(Ids.turnDelivery)
      yield* sql`INSERT INTO turn_deliveries ${sql.insert({ id: turnId, projectId, threadId: access.threadId, providerSessionId: access.sessionId, controllerGeneration: 1, state: 'delivered', origin: 'news', requestedAt: yield* timestamp, deliveredAt: yield* timestamp })}`
      yield* sql`INSERT INTO turn_delivery_inputs ${sql.insert({ projectId, deliveryId: turnId, userInputId: accepted.inputId, position: 1 })}`
    })
  return { projectId, coordinator, lead, turn }
})

describe('settings an agent reads and changes', () => {
  it.live('makes the change of a lead that has no task, naming it by no title', () =>
    Effect.gen(function* () {
      const { lead, turn } = yield* opened
      yield* turn(lead, 'news')
      assert.match(
        yield* callTool({ ...lead, taskId: null }, 'change_settings', { section: 'althar/tasks', change: { rounds: 5 } }),
        /^Changed Tasks/,
      )
    }).pipe(Effect.provide(runtime())),
  )

  it.live('keeps a loosening on a card where the turn is the person’s but names no message of theirs', () =>
    Effect.gen(function* () {
      const { coordinator, turn } = yield* opened
      yield* turn(coordinator, 'news')
      yield* callTool(coordinator, 'change_settings', { section: 'project/rules', change: { leadsReachWeb: false } })
      const card = /waits for them on a card/
      const turnId = 'turn_unknown'
      assert.match(
        yield* callTool({ ...coordinator, byPerson: true, turnId, messages: [] }, 'change_settings', {
          section: 'project/rules',
          change: { leadsReachWeb: true },
        }),
        card,
      )
      assert.match(
        yield* callTool({ ...coordinator, byPerson: true, turnId }, 'change_settings', {
          section: 'project/rules',
          change: { leadsReachWeb: true },
        }),
        card,
      )
    }).pipe(Effect.provide(runtime())),
  )

  it.live('can’t undo a change whose section Althar no longer has, and says which', () =>
    Effect.gen(function* () {
      const { coordinator, turn } = yield* opened
      yield* turn(coordinator, 'news')
      const sql = yield* SqlClient.SqlClient
      const at = yield* timestamp
      yield* sql`INSERT INTO setting_changes ${sql.insert({
        id: 'change_old',
        projectId: coordinator.projectId,
        section: 'project/retired',
        change: '{}',
        before: '{}',
        after: '{}',
        byKind: 'coordinator',
        byTaskId: null,
        threadId: coordinator.threadId,
        itemId: null,
        words: null,
        loosens: 0,
        state: 'done',
        createdAt: at,
        updatedAt: at,
      })}`
      assert.match(yield* callTool(coordinator, 'change_settings', { undo: 'change_old' }), /^There is no section project\/retired\./)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('refuses a section that isn’t there, a change it can’t find to undo, and a section with nothing to change', () =>
    Effect.gen(function* () {
      const { coordinator, turn } = yield* opened
      yield* turn(coordinator, 'news')
      assert.match(
        yield* callTool(coordinator, 'read_settings', { section: 'project/nowhere' }),
        /^There is no section project\/nowhere\. The sections: /,
      )
      assert.match(yield* callTool(coordinator, 'change_settings', { undo: 'change_none' }), /^There is no change change_none to undo\./)
      assert.match(
        yield* callTool(coordinator, 'change_settings', { section: 'althar/mcp-servers', change: { x: 1 } }),
        /^MCP servers has nothing to change here\. The person's own servers/,
      )
      assert.match(yield* callTool(coordinator, 'read_settings', { section: 'althar/mcp-servers' }), /keepTheSame/)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('reads a workspace that takes no workers as it does, and a section by an old address of the Althar settings', () =>
    Effect.gen(function* () {
      const { coordinator, turn } = yield* opened
      yield* turn(coordinator, 'news')
      assert.include(yield* callTool(coordinator, 'read_settings', { section: 'althar/computers' }), 'This workspace takes no workers.')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('keeps a loosening on a card, naming what it loosens, for each way the rules and the pull request route loosen', () =>
    Effect.gen(function* () {
      const { coordinator, lead, turn } = yield* opened
      yield* turn(coordinator, 'news')
      yield* turn(lead, 'news')
      const card = /waits for them on a card/
      // What is turned down first goes at once, as a tightening: loosening it again is what waits.
      yield* callTool(coordinator, 'change_settings', { section: 'project/rules', change: { permissions: 'ask', leadsReachWeb: false } })
      assert.match(
        yield* callTool(coordinator, 'change_settings', { section: 'project/rules', change: { sandboxHosts: ['example.org'] } }),
        card,
      )
      assert.match(yield* callTool(lead, 'change_settings', { section: 'project/rules', change: { sandboxCommands: ['make'] } }), card)
      assert.match(yield* callTool(coordinator, 'change_settings', { section: 'project/rules', change: { permissions: 'rules' } }), card)
      assert.match(yield* callTool(coordinator, 'change_settings', { section: 'project/rules', change: { leadsReachWeb: true } }), card)
      assert.match(
        yield* callTool(coordinator, 'change_settings', {
          section: 'project/rules',
          change: { commands: [{ pattern: 'npm publish', decision: 'allow', match: 'exact' }] },
        }),
        card,
      )
      assert.match(
        yield* callTool(coordinator, 'change_settings', {
          section: 'project/rules',
          change: { alwaysAsk: ['default-branch', 'force-push', 'many-branches', 'delete-branch', 'deploy', 'outside'] },
        }),
        card,
      )
      assert.match(
        yield* callTool(coordinator, 'change_settings', {
          section: 'althar/pull-requests',
          change: { shipRoute: { review: false, far: 'merge' } },
        }),
        card,
      )
      assert.match(
        yield* callTool(coordinator, 'change_settings', { section: 'althar/pull-requests', change: { postTeamReviews: true } }),
        card,
      )
    }).pipe(Effect.provide(runtime())),
  )

  it.live('goes at once with a change that tightens, undoes it by its id, and refuses to undo it twice', () =>
    Effect.gen(function* () {
      const { coordinator, turn } = yield* opened
      yield* turn(coordinator, 'news')
      const said = yield* callTool(coordinator, 'change_settings', { section: 'project/rules', change: { sandboxHosts: [] } })
      const plain = yield* callTool(coordinator, 'change_settings', { section: 'althar/pull-requests', change: { coAuthor: false } })
      const id = /undo: (\S+)\.$/.exec(plain)?.[1] ?? ''
      assert.notStrictEqual(id, '')
      assert.match(said, /^(Changed|Nothing changed)/)
      assert.match(yield* callTool(coordinator, 'change_settings', { undo: id }), /^Undid Pull requests/)
      assert.match(
        yield* callTool(coordinator, 'change_settings', { undo: id }),
        /^That change is undone already: there is nothing to undo\./,
      )
    }).pipe(Effect.provide(runtime())),
  )
})

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd, encoding: 'utf8' })

/** Opens a repository as a project, and makes a task in it, whose lead's access it gives. */
const taskIn = (path: string, title = 'Edge of setup', repositories?: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path })
    const task = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', { title }),
      projectId: project.projectId,
      title,
      ...(repositories === undefined ? {} : { repositories }),
    })
    const lead: ToolAccess = { role: 'lead', projectId: project.projectId, threadId: task.threadId, sessionId: 'none', taskId: task.taskId }
    return { project, task, lead }
  })

describe('the tools that set a folder up and record how', () => {
  it.live('refuse a repository the task doesn’t have, naming those it does', () =>
    Effect.gen(function* () {
      const { lead } = yield* taskIn(repository())
      assert.match(
        yield* callTool(lead, 'install_dependencies', { repository: 'nowhere' }),
        /^This task has no worktree of a repository called nowhere\. Its repositories: \S+\.$/,
      )
      assert.match(
        yield* callTool(lead, 'record_setup', { commands: ['make'], repository: 'nowhere' }),
        /^This task has no worktree of a repository called nowhere\. Its repositories: /,
      )
    }).pipe(Effect.provide(runtime())),
  )

  it.live('install_dependencies is a task’s lead’s or the coordinator’s, and a lead off a task is refused', () =>
    Effect.gen(function* () {
      const { lead } = yield* taskIn(repository())
      assert.match(
        yield* callTool({ ...lead, taskId: null }, 'install_dependencies', {}),
        /^This tool is for a task’s lead or the coordinator\./,
      )
    }).pipe(Effect.provide(runtime())),
  )

  it.live(
    'install_dependencies tells the coordinator its copies are made as each turn starts, and names none for a repository it hasn’t',
    () =>
      Effect.gen(function* () {
        const { project } = yield* taskIn(repository())
        const thread = yield* (yield* Coordinator).thread(project.projectId)
        const coordinator: ToolAccess = {
          role: 'coordinator',
          projectId: project.projectId,
          threadId: thread,
          taskId: null,
          sessionId: 'none',
        }
        assert.match(
          yield* callTool(coordinator, 'install_dependencies', {}),
          /^Your copy of \S+ isn't on this computer: your copies are made as each of your turns starts\./,
        )
        assert.match(
          yield* callTool(coordinator, 'install_dependencies', { repository: 'nowhere' }),
          /^The project has no repository called nowhere\. Its repositories: \S+\.$/,
        )
      }).pipe(Effect.provide(runtime())),
  )

  it.live('install_dependencies in a folder with nothing to install says there is no setup, and names what to do', () =>
    Effect.gen(function* () {
      const { lead } = yield* taskIn(repository())
      assert.match(
        yield* callTool(lead, 'install_dependencies', { repository: '  ' }),
        /^The repository has no setup recorded, and nothing Althar can tell to install: there is no lockfile or manifest it knows\. If it needs one, get the folder ready yourself and record what worked with record_setup\.$/,
      )
    }).pipe(Effect.provide(runtime())),
  )

  it.live('record_setup records that nothing is needed, and says which of the files it copies aren’t in the checkout', () =>
    Effect.gen(function* () {
      const path = repository()
      writeFileSync(join(path, '.gitignore'), '.env\n')
      git(path, 'add', '.')
      git(path, 'commit', '-q', '-m', 'Ignore .env')
      const { lead } = yield* taskIn(path)
      assert.strictEqual(
        yield* callTool(lead, 'record_setup', { commands: [], copy: [] }),
        'Recorded that ' + basename(path) + " needs nothing set up: later tasks' leads won't be asked again.",
      )
      const said = yield* callTool(lead, 'record_setup', { commands: ['true'], copy: ['.env'] })
      assert.include(said, 'In your folder now: Not in the checkout: .env.')
    }).pipe(Effect.provide(runtime())),
  )
})

/** Puts the task's lead on a worker, as an accepted plan names one. */
const onWorker = (taskId: string, workerId = `wrk_${'1'.repeat(32)}`) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const at = yield* timestamp
    const hex = () => randomBytes(16).toString('hex')
    const [definition, version] = [`wdef_${hex()}`, `wver_${hex()}`]
    yield* sql`INSERT INTO workflow_definitions (id, name, created_at) VALUES (${definition}, ${`placed-${hex()}`}, ${at})`
    yield* sql`INSERT INTO workflow_versions (id, definition_id, version, content_hash, definition, created_at)
      VALUES (${version}, ${definition}, 1, ${'0'.repeat(64)}, '{}', ${at})`
    yield* sql`INSERT INTO task_plans (id, project_id, task_id, workflow_version_id, parameters, proposed_by_actor_id, state, proposed_at, decided_at)
      SELECT ${`plan_${hex()}`}, project_id, id, ${version}, ${JSON.stringify({ workerId, steps: [] })},
        (SELECT id FROM actors LIMIT 1), 'accepted', ${at}, ${at}
      FROM tasks WHERE id = ${taskId}`
  })

describe('a task whose lead works on a worker, or whose worktree is gone', () => {
  it.live('is told its setup went on the worker, can’t install from here, and records for every worker without the files to copy', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { task, lead } = yield* taskIn(repository())
      yield* until(
        sql<{ setup: string | null }>`SELECT setup FROM folders WHERE task_id = ${task.taskId}`,
        (rows) => rows.length > 0 && rows.every((one) => setUpOf(one.setup) !== null),
      )
      yield* onWorker(task.taskId)
      const told = yield* (yield* Setups).told(task.taskId)
      assert.include(told ?? '', 'No setup ran in the worktree on ')
      assert.match(yield* callTool(lead, 'install_dependencies', {}), /^This task’s setup runs on its worker before the agent starts\./)
      assert.match(
        yield* callTool(lead, 'record_setup', { commands: ['bun install'], copy: ['.env'] }),
        /^Recorded \S+'s setup for workers: every worker runs it before a later task's lead starts there\. The setup on the workspace stays as it was\. Files to copy aren’t taken to a worker: record them on the workspace\.$/,
      )
      assert.match(
        yield* callTool(lead, 'record_setup', { commands: ['bun install'] }),
        /^Recorded \S+'s setup for workers: every worker runs it before a later task's lead starts there\. The setup on the workspace stays as it was\.$/,
      )
      // Kept with it, though a worker's folder, its run's own there, closes without one yet.
      assert.match(
        yield* callTool(lead, 'record_setup', { commands: ['bun install'], teardown: ['docker compose down'] }),
        /^Recorded \S+'s setup for workers: .+ The setup on the workspace stays as it was\. Its teardown is kept for workers, which don't run one yet\.$/,
      )
      assert.match(yield* callTool(lead, 'record_setup', { commands: [] }), /^Recorded that \S+ needs nothing more set up on a worker\.$/)
      const [kept] = yield* sql<{
        workerSetup: string | null
      }>`SELECT worker_setup FROM repository_bindings WHERE project_id = ${lead.projectId}`
      assert.deepInclude(JSON.parse(kept?.workerSetup ?? 'null'), { copy: [], commands: [] })
    }).pipe(Effect.provide(runtime())),
  )

  it.live('has nothing to set up or record where its worktree is no longer on this computer', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { task, lead } = yield* taskIn(repository())
      yield* sql`UPDATE folders SET state = 'cleaned' WHERE task_id = ${task.taskId}`
      assert.strictEqual(
        yield* callTool(lead, 'install_dependencies', {}),
        "The task's worktree isn't on this computer, so Althar can't set it up. Tell the person.",
      )
      assert.strictEqual(
        yield* callTool(lead, 'record_setup', { commands: ['make'] }),
        "The task's worktree isn't on this computer, so Althar can't record its setup. Tell the person.",
      )
      assert.isNull(yield* (yield* Setups).told(task.taskId))
    }).pipe(Effect.provide(runtime())),
  )

  it.live('works Local in the person’s own checkout: nothing to record from it', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { task, lead } = yield* taskIn(repository())
      yield* sql`UPDATE folders SET kind = 'checkout' WHERE task_id = ${task.taskId}`
      assert.strictEqual(
        yield* callTool(lead, 'record_setup', { commands: ['make'] }),
        "The task works Local, in the person's own checkout, which they set up themselves: there is no setup to record from it.",
      )
    }).pipe(Effect.provide(runtime())),
  )
})

describe('a setup the person emptied', () => {
  it.live('is shown as nothing beside what the lead would record, and the person is told it now does nothing once they agree', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { project, task, lead } = yield* taskIn(repository())
      yield* until(
        sql<{ setup: string | null }>`SELECT setup FROM folders WHERE task_id = ${task.taskId}`,
        (rows) => rows.length > 0 && rows.every((one) => setUpOf(one.setup) !== null),
      )
      const projects = yield* Projects
      const [binding] = yield* projects.repositories(project.projectId)
      yield* projects.setRepository({ projectId: project.projectId, repositoryId: binding?.id ?? '', setup: { copy: [], commands: [] } })
      const sessionId = yield* newId(Ids.providerSession)
      yield* sql`INSERT INTO provider_sessions ${sql.insert({ id: sessionId, projectId: lead.projectId, threadId: lead.threadId, agentId: 'codex', state: 'active', startedAt: yield* timestamp })}`
      const fiber = yield* Effect.forkChild(callTool({ ...lead, sessionId }, 'record_setup', { commands: [] }))
      const [asked] = yield* until(
        sql<{ id: string; payload: string }>`
          SELECT id, payload FROM attention_requests WHERE kind = 'question' AND state = 'open' AND task_id = ${task.taskId}`,
        (rows) => rows.length > 0,
        'Althar asked the person',
      )
      const message = (JSON.parse(asked?.payload ?? '{}') as { message: string }).message
      assert.include(message, 'Yours:\n(nothing)\n\nThe lead would record:\n(nothing)')
      yield* (yield* Questions).answer({
        envelope: yield* Runtime.envelope('attention.answer_question', {}),
        attentionId: asked?.id ?? '',
        answers: { replace: { values: ['replace'] } },
      })
      assert.match(yield* Fiber.join(fiber), /needs nothing set up/)
      const notices = (yield* items(task.threadId)).flatMap((item) => (item.kind === 'notice' ? [String(item.content.title)] : []))
      assert.deepStrictEqual(notices.length, 1)
      assert.match(notices[0] ?? '', /^Replaced your setup for \S+, as you agreed\. It now does nothing\.$/)
    }).pipe(Effect.provide(runtime())),
  )
})

describe('a project of several repositories', () => {
  /** A folder holding a repository for each name. */
  const folderOf = (...names: ReadonlyArray<string>) => {
    const folder = realpathSync(mkdtempSync(join(tmpdir(), 'althar-folder-')))
    for (const name of names) {
      const path = join(folder, name)
      mkdirSync(path)
      git(path, 'init', '-q', '-b', 'main')
      writeFileSync(join(path, 'README.md'), `# ${name}\n`)
      git(path, 'add', '.')
      git(path, 'commit', '-q', '-m', 'Start')
    }
    return folder
  }

  it.live('sets each up by name, asks which one a setup is for, and records the one named', () =>
    Effect.gen(function* () {
      const { lead } = yield* taskIn(folderOf('api', 'web'), 'Edge of setup', ['api', 'web'])
      const said = yield* callTool(lead, 'install_dependencies', {})
      assert.include(said, 'api has no setup recorded, and nothing Althar can tell to install')
      assert.include(said, 'web has no setup recorded, and nothing Althar can tell to install')
      assert.strictEqual(
        yield* callTool(lead, 'record_setup', { commands: ['make'] }),
        'Say which repository it is for, as repository: api, web.',
      )
      assert.strictEqual(
        yield* callTool(lead, 'record_setup', { commands: ['make'], repository: ' WEB ' }),
        "Recorded web's setup: Althar gets every later task's folder ready with it before its lead starts.",
      )
      assert.match(
        yield* callTool(lead, 'install_dependencies', { repository: 'nowhere' }),
        /^This task has no worktree of a repository called nowhere\. Its repositories: api, web\.$/,
      )
    }).pipe(Effect.provide(runtime())),
  )
})

describe('a review after a merge, as the person and the lead read it', () => {
  /** A review of the task's, kept as the reviewer left it. */
  const kept = (taskId: string, projectId: string, url: string, more: Record<string, unknown> = {}) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const at = yield* timestamp
      yield* sql`INSERT INTO merge_reviews ${sql.insert({
        url,
        taskId,
        projectId,
        number: null,
        base: null,
        head: null,
        state: 'found',
        reviewer: null,
        summary: 'It found things.',
        findings: '[]',
        attempts: 0,
        message: null,
        createdAt: at,
        updatedAt: at,
        ...more,
      })}`
    })

  it.live('reads a pull request without a number by the end of its address, and findings it can’t read as none', () =>
    Effect.gen(function* () {
      const { task, lead } = yield* taskIn(repository())
      yield* kept(task.taskId, lead.projectId, 'https://code.example/org/repo/pull/7', { state: 'clear', findings: '{"not":"a list"}' })
      yield* kept(task.taskId, lead.projectId, 'https://code.example/org/repo/pull/8', {
        number: 8,
        findings: JSON.stringify([{ severity: 'major', file: null, line: null, claim: 'It drops a row.' }]),
      })
      const [first, second] = yield* (yield* MergeReviews).ofTask(task.taskId)
      assert.deepInclude(first, { words: '7', number: null, state: 'clear', findings: [] })
      assert.deepInclude(second, { words: '#8', number: 8, state: 'found' })
      assert.strictEqual(second?.findings.length, 1)
      assert.isFalse(yield* (yield* MergeReviews).owns('thread_none'))
    }).pipe(Effect.provide(runtime())),
  )

  it.live('is left, saying how many findings it left by the pull request’s words, one finding or several', () =>
    Effect.gen(function* () {
      const { task, lead } = yield* taskIn(repository())
      const reviews = yield* MergeReviews
      yield* kept(task.taskId, lead.projectId, 'https://code.example/org/repo/pull/7', { number: 7 })
      yield* reviews.leave(task.taskId)
      yield* kept(task.taskId, lead.projectId, 'https://code.example/org/repo/pull/9', {
        findings: JSON.stringify([{ severity: 'nit', file: 'a.ts', line: 3, claim: 'Rename it.' }]),
      })
      yield* reviews.leave(task.taskId, 'https://code.example/org/repo/pull/9')
      const titles = (yield* items(lead.threadId)).flatMap((item) => (item.kind === 'notice' ? [String(item.content.title)] : []))
      assert.deepStrictEqual(titles, ['Left the 0 findings after #7 merged.', 'Left the 1 finding after 9 merged.'])
      assert.deepStrictEqual(
        (yield* reviews.ofTask(task.taskId)).map((one) => one.state),
        ['left', 'left'],
      )
      const refused = yield* Effect.flip(reviews.leave(task.taskId))
      assert.deepInclude(refused, { _tag: 'MergeReviewRefused', message: 'No review after a merge waits on you here.' })
    }).pipe(Effect.provide(runtime())),
  )

  it.live('is fixed by handing the lead each finding numbered, with where it is and what it is titled', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { task, lead } = yield* taskIn(repository())
      yield* kept(task.taskId, lead.projectId, 'https://code.example/org/repo/pull/12', {
        number: 12,
        findings: JSON.stringify([
          { severity: 'blocking', title: 'Drops a row', file: 'src/a.ts', line: 14, claim: 'It drops the last row.' },
          { severity: 'major', title: '', file: 'src/b.ts', line: null, claim: 'No bound.' },
          { severity: 'minor', title: null, file: null, line: null, claim: 'Unclear name.' },
        ]),
      })
      const reviews = yield* MergeReviews
      const sent = yield* Effect.flip(reviews.fix('task_none'))
      assert.deepInclude(sent, { _tag: 'MergeReviewRefused', message: 'No review after a merge waits on you here.' })
      const fixing = yield* reviews.fix(task.taskId)
      assert.strictEqual(fixing.threadId, lead.threadId)
      const [input] = yield* sql<{ body: string }>`SELECT body FROM user_inputs WHERE id = ${fixing.inputId ?? ''}`
      assert.include(input?.body ?? '', 'Fix what the review after #12 merged found.')
      assert.include(input?.body ?? '', '1. [blocking] Drops a row (src/a.ts:14)\n   It drops the last row.')
      assert.include(input?.body ?? '', '2. [major] (src/b.ts)\n   No bound.')
      assert.include(input?.body ?? '', '3. [minor]\n   Unclear name.')
      assert.strictEqual((yield* reviews.ofTask(task.taskId))[0]?.state, 'fixing')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('refuses a report where no review waits on the reviewer, and a choice about a task that isn’t there', () =>
    Effect.gen(function* () {
      const { lead } = yield* taskIn(repository())
      const reviews = yield* MergeReviews
      const report = { verdict: 'pass' as const, summary: 'Fine.', findings: [], model: null }
      const refused = yield* Effect.flip(reviews.reported({ threadId: lead.threadId, sessionId: 'none' }, report))
      assert.strictEqual(refused.message, 'No review is waiting on you.')
      const actor = (yield* Instance).personId
      const none = yield* Effect.flip(reviews.choose('task_none', 'none', actor))
      assert.deepInclude(none, { _tag: 'MergeReviewRefused', message: 'That task isn’t here any more.' })
      const noReviewer = yield* Effect.flip(reviews.choose(lead.taskId ?? '', 'review', actor))
      assert.deepInclude(noReviewer, {
        _tag: 'MergeReviewRefused',
        message: 'Its plan names no reviewer, so there is nobody to review it after it merges.',
      })
    }).pipe(Effect.provide(runtime())),
  )
  it.live(
    'keeps the person’s choice of a review after the merge while a change is open, and refuses one once a review waits to merge or all merged',
    () =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const { task, lead } = yield* taskIn(repository())
        const reviews = yield* MergeReviews
        const actor = (yield* Instance).personId
        const url = 'https://github.test/meridian/api/pull/4'
        const at = yield* timestamp
        yield* sql`INSERT INTO external_links ${sql.insert({ id: `xlink_${'4'.repeat(32)}`, projectId: lead.projectId, taskId: task.taskId, product: 'github', kind: 'change', externalId: '4', ref: '#4', key: '#4', url, ...snapshotColumns({ number: 4, state: 'open', repository: ['meridian', 'api'] }), createdAt: at, updatedAt: at })}`
        const chosen = yield* reviews.choose(task.taskId, 'none', actor)
        assert.strictEqual(chosen.task, 'none')
        assert.strictEqual((yield* reviews.choose(task.taskId, 'none', actor)).task, 'none')
        assert.isNull((yield* reviews.choose(task.taskId, null, actor)).task)
        // A review already saved for a pull request that hasn't merged keeps the choice from changing.
        yield* kept(task.taskId, lead.projectId, url, { state: 'owed', number: 4, head: null })
        const waiting = yield* Effect.flip(reviews.choose(task.taskId, 'none', actor))
        assert.deepInclude(waiting, {
          _tag: 'MergeReviewRefused',
          message: 'A pull request is waiting to merge with its review already saved. Change this choice after that merge finishes.',
        })
        const held = yield* Effect.flip(reviews.beforeChange(task.taskId, Effect.void))
        assert.deepInclude(held, { _tag: 'MergeReviewRefused' })
        // Once its head is saved it has merged: nothing is left to choose.
        yield* sql`UPDATE merge_reviews SET head = ${'a'.repeat(40)}, state = 'clear' WHERE url = ${url}`
        yield* sql`UPDATE external_links SET ${sql.update(snapshotColumns({ number: 4, state: 'merged', repository: ['meridian', 'api'] }))} WHERE task_id = ${task.taskId}`
        const done = yield* Effect.flip(reviews.choose(task.taskId, 'none', actor))
        assert.deepInclude(done, {
          _tag: 'MergeReviewRefused',
          message: 'It merged already: what its review after the merge does was settled then.',
        })
        assert.strictEqual(yield* reviews.beforeChange(task.taskId, Effect.succeed('went on')), 'went on')
      }).pipe(Effect.provide(runtime())),
  )
})
