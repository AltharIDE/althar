import { execFileSync } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { existsSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { MessageChannel } from 'node:worker_threads'

import { Api, clientProtocol, emitterPort } from '@althar/contracts'
import { Ids, newId, type ProjectId } from '@althar/domain'
import type { PermissionRequest } from '@althar/provider-adapters'
import { played, type Script, script } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Context, Deferred, Duration, Effect, Fiber, Layer } from 'effect'
import { RpcClient } from 'effect/rpc'
import { SqlClient } from 'effect/sql'
import { until } from '@althar/testing/effect'

import { connection, services } from '../../../src/api/api'
import { Secrets } from '../../../src/connections/secrets'
import { Sessions } from '../../../src/sessions/sessions'
import { Policies, ruleSetOf } from '../../../src/policy/policies'
import { decide } from '../../../src/policy/rules/rules'
import { Instance } from '../../../src/store/instance/instance'
import { envelope } from '../../../src/store/records/envelope'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import { Folders } from '../../../src/workspace/projects/folders'

import { fakeAgents, fakeConnectors, late, repository, ROOMY, tick } from '../../support/support'

/*
 * The person's chats with no project, on a workspace that is their own computer (workflow/tasks/computerChats.ts): a place
 * Althar makes once, in the profile, which no list of projects shows; its chats asides in copies of an empty repository with
 * no remote, briefed as a chat of no project, with everything allowed but what can't be undone; pins, one person's own;
 * and the chats quiet a week put away, unless pinned.
 *
 * A chat is offered none of the tools a lead, a reviewer or the coordinator is known by, so the fake agent plays it as a
 * helper: its turns are scripted under `helper`.
 */

const commandId = () => `cmd_${randomBytes(16).toString('hex')}`

const git = (cwd: string, ...args: ReadonlyArray<string>) =>
  execFileSync('git', [...args], { cwd })
    .toString()
    .trim()

const STEPS = [{ key: 'implement', agentId: 'codex', model: null, skipped: false }] as const

/** A window's connection to a runtime on `database`, on a computer that is the person's own where `ownComputer` names it. */
const connected = (options: { readonly database?: string; readonly ownComputer?: string; readonly agent?: Script } = {}) =>
  Effect.gen(function* () {
    const channel = new MessageChannel()
    yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
    const context = yield* Layer.build(
      services({
        database: options.database ?? ':memory:',
        worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-worktrees-')),
        appVersion: '0.0.0-test',
        deviceName: 'Test Mac',
        agents: fakeAgents(options.agent === undefined ? {} : { script: options.agent }),
        secrets: Secrets.memory(),
        connectors: fakeConnectors({}),
        accountsRoot: mkdtempSync(join(tmpdir(), 'althar-accounts-')),
        artifactsRoot: mkdtempSync(join(tmpdir(), 'althar-artifacts-')),
        busy: { machine: ROOMY },
        checksAppear: Duration.zero,
        ...(options.ownComputer === undefined ? {} : { ownComputer: { name: options.ownComputer } }),
      }),
    )
    yield* Effect.forkScoped(
      Layer.launch(
        connection(
          emitterPort(channel.port1, (data) => data),
          { kind: 'window' },
        ),
      ).pipe(Effect.provideContext(context)),
    )
    const protocol = yield* Layer.build(clientProtocol(emitterPort(channel.port2, (data) => data)))
    const client = yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
    const store = <A, E, R>(effect: Effect.Effect<A, E, R>) => effect.pipe(Effect.provideContext(context as Context.Context<R>))
    const sql = <A extends object>(query: (sql: SqlClient.SqlClient) => Effect.Effect<ReadonlyArray<A>, unknown>) =>
      store(Effect.flatMap(SqlClient.SqlClient, query))
    return { client, store, sql }
  })

/** The place's id, as GetMachine says it, or a failure where the workspace keeps none. */
const placeOf = (client: Effect.Success<ReturnType<typeof connected>>['client']) =>
  Effect.map(client.GetMachine({}), (machine) => machine.chats?.projectId ?? assert.fail('No place for chats with no project'))

/** Its repository, where its one binding is on this device. */
const folderOf = (sql: Effect.Success<ReturnType<typeof connected>>['sql'], projectId: string) =>
  Effect.map(
    sql((sql) => sql<{ path: string }>`SELECT path FROM repository_locations WHERE project_id = ${projectId}`),
    ([row]) => row?.path ?? assert.fail('The place has no repository'),
  )

describe('chats with no project, on the person’s own computer', () => {
  it.live('keep a place made once, across restarts, made again where its folder went, and in no list of projects', () => {
    const database = join(mkdtempSync(join(tmpdir(), 'althar-profile-')), 'althar.sqlite')
    return Effect.gen(function* () {
      const first = yield* Effect.scoped(
        Effect.gen(function* () {
          const { client, store, sql } = yield* connected({ database, ownComputer: 'Studio' })
          const machine = yield* client.GetMachine({})
          const place = machine.chats?.projectId ?? assert.fail('No place for chats with no project')
          assert.strictEqual(machine.chats?.computer, 'Studio')
          // A repository in the profile, beside the store: an empty first commit on main, and no remote.
          const folder = yield* folderOf(sql, place)
          assert.strictEqual(folder, join(realpathSync(dirname(database)), 'computer'))
          assert.strictEqual(git(folder, 'rev-parse', '--abbrev-ref', 'HEAD'), 'main')
          assert.strictEqual(git(folder, 'log', '--format=%s'), 'Initial commit')
          assert.strictEqual(git(folder, 'ls-files'), '')
          assert.strictEqual(git(folder, 'remote'), '')
          // Everything allowed in its rules, whatever new projects start with.
          assert.isTrue((yield* store(Effect.flatMap(Policies, (policies) => policies.current(place as ProjectId)))).rules.allowEverything)
          // None of the person's projects: not listed, not on the home, not named by a link to it.
          const grant = yield* store(Effect.flatMap(Folders, (folders) => folders.allow(repository())))
          const project = yield* client.OpenProject({ commandId: commandId(), grant })
          assert.deepStrictEqual(
            (yield* client.ListProjects()).projects.map((one) => one.id),
            [project.id],
          )
          assert.deepStrictEqual(
            (yield* client.GetHome({})).projects.map((one) => one.id),
            [project.id],
          )
          assert.deepStrictEqual(yield* client.FindProjects({ named: place }), [])
          return { place, folder }
        }),
      )
      // Started again, it is the same place, renamed where the computer was.
      yield* Effect.scoped(
        Effect.gen(function* () {
          const { client, sql } = yield* connected({ database, ownComputer: 'Studio Mac' })
          assert.deepStrictEqual((yield* client.GetMachine({})).chats, { projectId: first.place, computer: 'Studio Mac' })
          const places = yield* sql((sql) => sql<{ name: string }>`SELECT name FROM projects WHERE kind = 'computer'`)
          assert.deepStrictEqual(places, [{ name: 'Studio Mac' }])
        }),
      )
      // Its folder taken away, it is made again where it was, for the same place.
      rmSync(first.folder, { recursive: true, force: true })
      yield* Effect.scoped(
        Effect.gen(function* () {
          const { client } = yield* connected({ database, ownComputer: 'Studio Mac' })
          assert.strictEqual(yield* placeOf(client), first.place)
          assert.strictEqual(git(first.folder, 'log', '--format=%s'), 'Initial commit')
        }),
      )
    })
  })

  it.live('keep no place on a workspace that isn’t the person’s own computer', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, sql } = yield* connected()
        assert.isUndefined((yield* client.GetMachine({})).chats)
        assert.deepStrictEqual(yield* sql((sql) => sql`SELECT id FROM projects WHERE kind = 'computer'`), [])
      }),
    ),
  )

  it.live('answer in a copy with no remote, briefed as a chat of no project, and never leave Scratch for the board', () => {
    const agent = script({ helper: [[{ say: 'Hello! What can I do?' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const { client, sql } = yield* connected({ ownComputer: 'Studio', agent })
        const place = yield* placeOf(client)
        const chat = yield* client.StartTask({
          commandId: commandId(),
          projectId: place,
          title: 'Hi',
          description: 'Hi',
          steps: [...STEPS],
          chat: true,
        })
        yield* until(client.GetThread({ threadId: chat.threadId }), (thread) =>
          thread.items.some((item) => item.kind === 'agent_message' && JSON.stringify(item.content).includes('Hello! What can I do?')),
        )
        played(agent)
        // A copy of the place's empty repository, with nothing fetched into it and no remote to fetch from.
        const [copy] = yield* sql((sql) => sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${chat.id}`)
        const folder = copy?.path ?? assert.fail('The chat has no folder')
        assert.strictEqual(git(folder, 'remote'), '')
        assert.strictEqual(git(folder, 'rev-parse', 'HEAD'), git(yield* folderOf(sql, place), 'rev-parse', 'main'))
        // Briefed lightly, as a chat on this computer of no project: no coordinator, no board.
        const prompt = agent.given[0]?.prompt ?? assert.fail('The chat was given no prompt')
        assert.include(prompt, "You are a quick chat in Althar, which the person opened from Althar's workspace, on their own computer")
        assert.include(prompt, 'a greeting gets a greeting back')
        assert.include(prompt, `You start in a folder of your own, ${folder}`)
        assert.include(prompt, "Deleting or moving away what isn't your own asks them first")
        assert.notInclude(prompt, 'coordinator')
        assert.notInclude(prompt, 'board')
        // The place's own conversation never starts: it has none to have.
        const coordinators = yield* sql(
          (sql) => sql`SELECT s.id FROM provider_sessions s JOIN threads t ON t.id = s.thread_id
            WHERE t.kind = 'coordinator' AND t.project_id = ${place}`,
        )
        assert.lengthOf(coordinators, 0)
        // Nothing moves it to the board, the person's asking included; and no task is made there but a chat.
        const refused = yield* Effect.flip(client.ShelveTask({ commandId: commandId(), taskId: chat.id, shelf: null }))
        assert.deepInclude(refused, { code: { _tag: 'TaskRefused', why: 'no_board' } })
        assert.strictEqual(refused.message, 'A chat with no project has no board to go on.')
        const task = yield* Effect.flip(
          client.StartTask({ commandId: commandId(), projectId: place, title: 'Build it', steps: [...STEPS] }),
        )
        assert.deepInclude(task, { code: { _tag: 'TaskRefused', why: 'no_board' } })
        assert.deepStrictEqual(yield* sql((sql) => sql`SELECT shelf FROM tasks WHERE id = ${chat.id}`), [{ shelf: 'scratch' }])
      }),
    )
  })

  it.live('write outside their folder as the person can, where a project that asks would ask, and ask before deleting there', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, store } = yield* connected({ ownComputer: 'Studio' })
        const place = yield* placeOf(client)
        const grant = yield* store(Effect.flatMap(Folders, (folders) => folders.allow(repository())))
        const project = yield* client.OpenProject({ commandId: commandId(), grant })
        const person = yield* store(Effect.map(Instance, (instance) => instance.personId))
        // A project whose person has everything asked about but what each kind lets through.
        yield* store(Effect.flatMap(Policies, (policies) => policies.set(project.id, { allowEverything: false }, person)))
        const rulesOf = (projectId: string) =>
          store(
            Effect.map(
              Effect.flatMap(Policies, (policies) => policies.current(projectId as ProjectId)),
              (policy) => ruleSetOf(policy.rules),
            ),
          )
        const chat = yield* rulesOf(place)
        const asking = yield* rulesOf(project.id)
        const elsewhere = mkdtempSync(join(tmpdir(), 'althar-documents-'))
        writeFileSync(join(elsewhere, 'notes.txt'), 'Notes\n')
        const worktree = mkdtempSync(join(tmpdir(), 'althar-chat-'))
        const run = (title: string, project: typeof chat) =>
          decide({ sessionId: 's', toolCallId: 't', title, kind: 'execute', paths: [], options: [] } satisfies PermissionRequest, {
            worktree,
            defaultBranch: 'main',
            project,
            // The temporary folder is the person's documents here, not where commands throw things away.
            scratch: ['/dev/null'],
          }).verdict
        const write = `echo hello > ${join(elsewhere, 'hello.txt')}`
        assert.strictEqual(run(write, chat), 'allow')
        assert.strictEqual(run(write, asking), 'ask')
        assert.strictEqual(run(`rm ${join(elsewhere, 'notes.txt')}`, chat), 'ask')
        assert.strictEqual(run(`mv ${join(elsewhere, 'notes.txt')} ${worktree}`, chat), 'ask')
        assert.strictEqual(run('cat ~/.ssh/id_ed25519', chat), 'deny')
      }),
    ),
  )

  it.live('are pinned by one person, latest first, and unpinned', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, store, sql } = yield* connected({ ownComputer: 'Studio' })
        const place = yield* placeOf(client)
        const start = (title: string) =>
          client.StartTask({ commandId: commandId(), projectId: place, title, steps: [...STEPS], chat: true })
        const [first, second, third] = yield* Effect.forEach(['First', 'Second', 'Third'], start)
        const pin = (taskId: string, pinned: boolean) => client.PinTask({ commandId: commandId(), taskId, pinned })
        const pins = Effect.map(client.GetPins({ projectId: place }), (ids): ReadonlyArray<string | undefined> => ids)
        yield* pin(first?.id ?? '', true)
        yield* pin(second?.id ?? '', true)
        // Pinned again, it stays where it was pinned first.
        yield* pin(first?.id ?? '', true)
        assert.deepStrictEqual(yield* pins, [second?.id, first?.id])
        yield* pin(first?.id ?? '', false)
        yield* pin(third?.id ?? '', false)
        assert.deepStrictEqual(yield* pins, [second?.id])
        yield* pin(first?.id ?? '', true)
        assert.deepStrictEqual(yield* pins, [first?.id, second?.id])
        // Another's pins are theirs: the person's list has none of them, and theirs none of the person's.
        const other = yield* store(Effect.map(Instance, (instance) => instance.coordinatorId))
        yield* sql(
          (sql) =>
            sql`INSERT INTO pins ${sql.insert({ actorId: other, taskId: third?.id ?? '', projectId: place, pinnedAt: new Date().toISOString() })}`,
        )
        assert.deepStrictEqual(yield* pins, [first?.id, second?.id])
      }),
    ),
  )

  it.live('quiet a week are put away, but for one pinned or said to lately, and come back when written to', () => {
    const agent = script({
      helper: [[{ say: 'One.' }], [{ say: 'Two.' }], [{ say: 'Three.' }], [{ say: 'Back again.' }]],
    })
    return Effect.scoped(
      Effect.gen(function* () {
        const { client, store, sql } = yield* connected({ ownComputer: 'Studio', agent })
        yield* store(late())
        const place = yield* placeOf(client)
        const chats = yield* Effect.forEach(['Quiet', 'Pinned', 'Recent'], (title) =>
          Effect.gen(function* () {
            const chat = yield* client.StartTask({
              commandId: commandId(),
              projectId: place,
              title,
              description: title,
              steps: [...STEPS],
              chat: true,
            })
            yield* until(client.GetThread({ threadId: chat.threadId }), (thread) =>
              thread.items.some((item) => item.kind === 'agent_message'),
            )
            // Its turn over, as a chat that said its last.
            yield* until(
              sql((sql) => sql`SELECT id FROM turn_deliveries WHERE thread_id = ${chat.threadId} AND state IN ('pending', 'delivered')`),
              (rows) => rows.length === 0,
            )
            return chat
          }),
        )
        const [quiet, pinned, recent] = chats
        // The quiet and the pinned last heard from eight days ago; the recent one now.
        const eightDays = new Date(Date.now() - Duration.toMillis(Duration.days(8))).toISOString()
        for (const chat of [quiet, pinned])
          yield* sql((sql) =>
            Effect.andThen(
              sql`UPDATE tasks SET created_at = ${eightDays} WHERE id = ${chat?.id ?? ''}`,
              sql`UPDATE thread_items SET created_at = ${eightDays} WHERE thread_id = ${chat?.threadId ?? ''}`,
            ),
          )
        yield* client.PinTask({ commandId: commandId(), taskId: pinned?.id ?? '', pinned: true })
        yield* store(tick('ComputerChats.archive'))
        const states = yield* sql((sql) => sql<{ id: string; state: string }>`SELECT id, state FROM tasks WHERE project_id = ${place}`)
        const stateOf = (id: string | undefined) => states.find((row) => row.id === id)?.state
        assert.strictEqual(stateOf(quiet?.id), 'done')
        assert.strictEqual(stateOf(pinned?.id), 'open')
        assert.strictEqual(stateOf(recent?.id), 'open')
        // Written to again, it is a chat again, and answers.
        yield* client.Send({ commandId: commandId(), threadId: quiet?.threadId ?? '', body: 'Still there?', disposition: 'after_current' })
        yield* until(client.GetThread({ threadId: quiet?.threadId ?? '' }), (thread) =>
          thread.items.some((item) => item.kind === 'agent_message' && JSON.stringify(item.content).includes('Back again.')),
        )
        yield* until(
          sql((sql) => sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${quiet?.id ?? ''}`),
          ([row]) => row?.state === 'open',
        )
        played(agent)
        // Settled again by the next round only once it has been quiet a week again.
        yield* store(tick('ComputerChats.archive'))
        assert.strictEqual(
          (yield* sql((sql) => sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${quiet?.id ?? ''}`))[0]?.state,
          'open',
        )
        assert.isTrue(existsSync(join(yield* folderOf(sql, place), '.git')))
      }),
    )
  })

  it.live('are read again as each is put away: one pinned, said to or asking since the sweep found it quiet stays as it is', () => {
    const agent = script({
      helper: [[{ say: 'One.' }], [{ say: 'Two.' }], [{ say: 'Three.' }], [{ say: 'Four.' }], [{ say: 'Answered.' }]],
    })
    return Effect.scoped(
      Effect.gen(function* () {
        const { client, store, sql } = yield* connected({ ownComputer: 'Studio', agent })
        yield* store(late())
        const place = yield* placeOf(client)
        const chats = yield* Effect.forEach(['Pinned', 'Said to', 'Asking', 'Quiet'], (title) =>
          Effect.gen(function* () {
            const chat = yield* client.StartTask({
              commandId: commandId(),
              projectId: place,
              title,
              description: title,
              steps: [...STEPS],
              chat: true,
            })
            yield* until(client.GetThread({ threadId: chat.threadId }), (thread) =>
              thread.items.some((item) => item.kind === 'agent_message'),
            )
            yield* until(
              sql((sql) => sql`SELECT id FROM turn_deliveries WHERE thread_id = ${chat.threadId} AND state IN ('pending', 'delivered')`),
              (rows) => rows.length === 0,
            )
            const eightDays = new Date(Date.now() - Duration.toMillis(Duration.days(8))).toISOString()
            yield* sql((sql) =>
              Effect.andThen(
                sql`UPDATE tasks SET created_at = ${eightDays} WHERE id = ${chat.id}`,
                sql`UPDATE thread_items SET created_at = ${eightDays} WHERE thread_id = ${chat.threadId}`,
              ),
            )
            return chat
          }),
        )
        const [pinned, saidTo, asking, quiet] = chats
        // Found quiet by a sweep a week ago, as it reads them...
        const quietSince = new Date(Date.now() - Duration.toMillis(Duration.days(7))).toISOString()
        // ...then, before each is put away, one pinned, one said to, one asking the person something.
        yield* client.PinTask({ commandId: commandId(), taskId: pinned?.id ?? '', pinned: true })
        yield* client.Send({ commandId: commandId(), threadId: saidTo?.threadId ?? '', body: 'And now?', disposition: 'after_current' })
        yield* store(
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            yield* sql`INSERT INTO attention_requests ${sql.insert({
              id: yield* newId(Ids.attentionRequest),
              projectId: place,
              taskId: asking?.id ?? '',
              kind: 'question',
              state: 'open',
              createdAt: quietSince,
            })}`
          }),
        )
        const putAway = (taskId: string | undefined) =>
          store(
            Effect.gen(function* () {
              const instance = yield* Instance
              const said = yield* envelope('task.mark_done', { taskId }, undefined, instance.systemId)
              return yield* (yield* Tasks).putAway({ envelope: said, taskId: taskId ?? '', quietSince })
            }),
          )
        assert.isFalse(yield* putAway(pinned?.id))
        assert.isFalse(yield* putAway(saidTo?.id))
        assert.isFalse(yield* putAway(asking?.id))
        assert.isTrue(yield* putAway(quiet?.id))
        const states = yield* sql((sql) => sql<{ id: string; state: string }>`SELECT id, state FROM tasks WHERE project_id = ${place}`)
        const stateOf = (id: string | undefined) => states.find((row) => row.id === id)?.state
        assert.deepStrictEqual(
          [pinned, saidTo, asking, quiet].map((chat) => stateOf(chat?.id)),
          ['open', 'open', 'open', 'done'],
        )
        // The one said to is answered: nothing let its turn go.
        yield* until(client.GetThread({ threadId: saidTo?.threadId ?? '' }), (thread) =>
          thread.items.some((item) => item.kind === 'agent_message' && JSON.stringify(item.content).includes('Answered.')),
        )
        // The call waits still.
        const [call] = yield* sql((sql) => sql<{ state: string }>`SELECT state FROM attention_requests WHERE task_id = ${asking?.id ?? ''}`)
        assert.strictEqual(call?.state, 'open')
        played(agent)
      }),
    )
  })

  it.live('are never put away between being written to and what was said being kept, nor their agent stopped after', () => {
    const agent = script({ helper: [[{ say: 'One.' }], [{ say: 'Still here.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const { client, store, sql } = yield* connected({ ownComputer: 'Studio', agent })
        yield* store(late())
        const place = yield* placeOf(client)
        const chat = yield* client.StartTask({
          commandId: commandId(),
          projectId: place,
          title: 'Written to',
          description: 'Written to',
          steps: [...STEPS],
          chat: true,
        })
        yield* until(client.GetThread({ threadId: chat.threadId }), (thread) => thread.items.some((item) => item.kind === 'agent_message'))
        yield* until(
          sql((sql) => sql`SELECT id FROM turn_deliveries WHERE thread_id = ${chat.threadId} AND state IN ('pending', 'delivered')`),
          (rows) => rows.length === 0,
        )
        const eightDays = new Date(Date.now() - Duration.toMillis(Duration.days(8))).toISOString()
        yield* sql((sql) =>
          Effect.andThen(
            sql`UPDATE tasks SET created_at = ${eightDays} WHERE id = ${chat.id}`,
            sql`UPDATE thread_items SET created_at = ${eightDays} WHERE thread_id = ${chat.threadId}`,
          ),
        )
        const quietSince = new Date(Date.now() - Duration.toMillis(Duration.days(7))).toISOString()
        // The person writes to it, held after it was brought back and before what they said is kept...
        const reached = yield* Deferred.make<void>()
        const gate = yield* Deferred.make<void>()
        const writing = yield* Effect.forkChild(
          store(
            Effect.gen(function* () {
              const sessions = yield* Sessions
              const said = yield* envelope('thread.send', { threadId: chat.threadId, body: 'Still there?' })
              return yield* (yield* Tasks).writtenTo(
                chat.id,
                Effect.gen(function* () {
                  yield* Deferred.succeed(reached, undefined)
                  yield* Deferred.await(gate)
                  return yield* sessions.send({
                    envelope: said,
                    threadId: chat.threadId,
                    body: 'Still there?',
                    disposition: 'after_current',
                    sender: { kind: 'window' },
                  })
                }),
              )
            }),
          ),
        )
        yield* Deferred.await(reached)
        // ...as the sweep puts it away, found quiet: it waits for what was said, and then leaves it.
        const sweeping = yield* Effect.forkChild(
          store(
            Effect.gen(function* () {
              const instance = yield* Instance
              const said = yield* envelope('task.mark_done', { taskId: chat.id }, undefined, instance.systemId)
              return yield* (yield* Tasks).putAway({ envelope: said, taskId: chat.id, quietSince })
            }),
          ),
        )
        // Given every chance to go: unheld, it would put the chat away now.
        yield* Effect.repeat(Effect.yieldNow, { times: 200 })
        const [held] = yield* sql((sql) => sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${chat.id}`)
        assert.strictEqual(held?.state, 'open')
        yield* Deferred.succeed(gate, undefined)
        yield* Fiber.join(writing)
        assert.isFalse(yield* Fiber.join(sweeping))
        // It is answered: no agent of it was stopped.
        yield* until(client.GetThread({ threadId: chat.threadId }), (thread) =>
          thread.items.some((item) => item.kind === 'agent_message' && JSON.stringify(item.content).includes('Still here.')),
        )
        const [after] = yield* sql((sql) => sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${chat.id}`)
        assert.strictEqual(after?.state, 'open')
        played(agent)
      }),
    )
  })
})
