import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, statSync, symlinkSync, writeFileSync } from 'node:fs'
import { homedir, tmpdir } from 'node:os'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { agents, type SessionEvent } from '@althar/provider-adapters'
import { putObject, readInstalls, setActive, withInstall, writeInstalls } from '@althar/skills'
import { assert, describe, it } from '@effect/vitest'
import { install, run, tree } from '../../../../skills/tests/support'
import { Effect, Layer, Stream } from 'effect'
import { SqlClient } from 'effect/sql'

import { Agents, type AgentEntry, type RuntimeOptions } from '../../../src/store/instance/config'
import { type Failure, Failures, failuresLayer } from '../../../src/store/instance/failures'
import { Sessions } from '../../../src/sessions/sessions'
import { onlyReads } from '../../../src/sessions/state'
import { listSkills, runSkills } from '../../../src/agents/tools/skills'
import { ownSkills } from '../../../src/read/host/hostReads'
import { recorder, transcript } from '../../../src/store/threads/threads'
import { Queries } from '../../../src/read/queries/queries'
import { listedCommands } from '../../../src/read/queries/thread'
import { watchedOf } from '../../../src/store/instance/live'
import {
  definition,
  fakeAgents,
  items,
  lastSession,
  notices,
  probeMetas,
  runtime,
  sessionMetas,
  sessionsAsked,
  task,
  turns,
  until,
} from '../../support/support'

/*
 * Althar-selected skills reach a task's lead on every agent the registry says how to give them to, from Althar's own
 * folder, for that session alone (docs/plans/skills-across-harnesses.md): never in the worktree, never another role.
 */

const skill = (name: string) => ({
  'SKILL.md': `---\nname: ${name}\ndescription: Use when testing ${name}.\n---\nDo ${name}.\n`,
})

/** A store of the person's own skills, each turned on but those left off. */
const makeStore = async (skills: Record<string, Record<string, string>>, off: ReadonlyArray<string> = []) => {
  const root = mkdtempSync(join(tmpdir(), 'althar-skills-store-'))
  for (const [id, files] of Object.entries(skills)) await install(root, id, files, !off.includes(id))
  return { root }
}

/** Every SKILL.md under a folder, however deep. */
const skillFilesUnder = (folder: string): Array<string> =>
  existsSync(folder)
    ? readdirSync(folder, { recursive: true, encoding: 'utf8' })
        .filter((path) => path.endsWith('SKILL.md'))
        .map((path) => join(folder, path))
    : []

/** Where the last session of an agent was given its skills, one folder per skill, as the registry lays them out for it. */
const skillsFolderOf = (agentId: string, root: string) => {
  if (agentId === 'claude-code') return join(sessionMetas.at(-1)?.options?.skills ?? '', 'skills')
  if (agentId === 'opencode') return lastSession()?.options?.skills ?? ''
  const [run = ''] = readdirSync(join(root, 'runs'))
  return join(root, 'runs', run, agentId, '.agents', 'skills')
}

/** The skills a thread's last session was given, as its record of becoming active says. */
const givenTo = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ payload: string }>`
      SELECT e.payload FROM record_events e JOIN provider_sessions s ON s.id = e.aggregate_id
      WHERE s.thread_id = ${threadId} AND e.type = 'provider_session.active' ORDER BY e.sequence DESC LIMIT 1`
    return (JSON.parse(row?.payload ?? '{}') as { skills?: Array<{ id: string; treeHash: string }> }).skills ?? []
  })

/** The brief a lead's session started from, as the fake agent echoes it back. */
const briefOf = (threadId: string) => {
  const echoed = (text: unknown): text is string => typeof text === 'string' && text.startsWith('echo: You are working')
  const brief = (rows: ReadonlyArray<{ readonly content: Record<string, unknown> }>) => rows.map((item) => item.content.text).find(echoed)
  return Effect.map(
    until(items(threadId), (rows) => brief(rows) !== undefined),
    (rows) => brief(rows) ?? '',
  )
}

const worktreeOf = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ path: string }>`
      SELECT w.path FROM folders w JOIN threads t ON t.task_id = w.task_id WHERE t.id = ${threadId} LIMIT 1`
    return row?.path ?? ''
  })

/** Runs a test against a runtime with a skills store of the given skills. */
const withStore = <A, E, R>(
  skills: Record<string, Record<string, string>>,
  body: (store: NonNullable<RuntimeOptions['skills']>) => Effect.Effect<A, E, R>,
  off: ReadonlyArray<string> = [],
) =>
  Effect.flatMap(
    Effect.promise(() => makeStore(skills, off)),
    // With failures said to a listener, as the app's are, so a test hears what is reported.
    (store) => body(store).pipe(Effect.provide(runtime(':memory:', {}, { skills: store }).pipe(Layer.provideMerge(failuresLayer)))),
  )

describe('skills for a task’s lead', () => {
  it.live('gives the lead the active skills as a plugin in the store, outside the worktree, and removes it when the session ends', () =>
    withStore({ alpha: skill('alpha'), beta: skill('beta') }, (skills) =>
      Effect.gen(function* () {
        const sessions = yield* Sessions
        const { task: created } = yield* task()
        const before = sessionMetas.length
        yield* sessions.start({ threadId: created.threadId, agentId: 'claude-code' })
        assert.isTrue(sessionMetas.length > before)
        const meta = sessionMetas.at(-1)
        assert.strictEqual(meta?.role, 'lead')
        const plugin = meta?.options?.skills ?? ''
        assert.isTrue(plugin.startsWith(join(skills.root, 'runs')), plugin)
        assert.include(readFileSync(join(plugin, 'skills', 'alpha', 'SKILL.md'), 'utf8'), 'name: alpha')
        assert.include(readFileSync(join(plugin, '.claude-plugin', 'plugin.json'), 'utf8'), '"name": "althar"')
        // Its session is asked to load that folder as a local plugin, as Claude Code's own session options name it.
        const asked = sessionsAsked.findLast((one) => one.agentId === 'claude-code')?.params._meta as
          | { claudeCode?: { options?: { plugins?: unknown } } }
          | undefined
        assert.deepStrictEqual(asked?.claudeCode?.options?.plugins, [{ type: 'local', path: plugin }])
        assert.isTrue(existsSync(join(plugin, 'skills', 'beta', 'SKILL.md')))
        // Never in the worktree: no skill root, no copy of a skill file in it.
        const worktree = yield* worktreeOf(created.threadId)
        assert.isFalse(plugin.startsWith(worktree))
        // The session's record says which skills it was given, each at the version it got.
        const given = yield* givenTo(created.threadId)
        // Its brief names them and asks it to load one that fits.
        const brief = yield* briefOf(created.threadId)
        assert.include(brief, 'Althar has given you skills for this task: alpha, beta.')
        assert.include(brief, 'load it and follow it')
        assert.deepStrictEqual(
          given.map(({ id }) => id),
          ['alpha', 'beta'],
        )
        for (const { treeHash } of given) assert.match(treeHash, /^[0-9a-f]{64}$/)
        for (const root of ['.claude', '.agents', '.opencode', 'openspec']) assert.isFalse(existsSync(join(worktree, root)), root)
        yield* sessions.stop(created.threadId)
        assert.isFalse(existsSync(plugin))
      }),
    ),
  )

  it.live('gives a Codex lead the same skills as an added directory', () =>
    withStore({ alpha: skill('alpha'), beta: skill('beta') }, (skills) =>
      Effect.gen(function* () {
        const sessions = yield* Sessions
        const { task: created } = yield* task()
        yield* sessions.start({ threadId: created.threadId, agentId: 'codex' })
        const [run = ''] = readdirSync(join(skills.root, 'runs'))
        const folder = join(skills.root, 'runs', run, 'codex')
        assert.include(readFileSync(join(folder, '.agents', 'skills', 'alpha', 'SKILL.md'), 'utf8'), 'name: alpha')
        // Its session is asked to add that folder, whose `.agents/skills` codex-acp makes one of Codex's skill roots.
        assert.deepStrictEqual(sessionsAsked.findLast((one) => one.agentId === 'codex')?.params.additionalDirectories, [folder])
        assert.include(readFileSync(join(folder, '.agents', 'skills', 'beta', 'SKILL.md'), 'utf8'), 'name: beta')
        // Its brief names what it got.
        assert.include(yield* briefOf(created.threadId), 'Althar has given you skills for this task: alpha, beta.')
        assert.deepStrictEqual(
          (yield* givenTo(created.threadId)).map(({ id }) => id),
          ['alpha', 'beta'],
        )
        const worktree = yield* worktreeOf(created.threadId)
        for (const root of ['.claude', '.agents', '.opencode', 'openspec']) assert.isFalse(existsSync(join(worktree, root)), root)
        yield* sessions.stop(created.threadId)
        assert.isFalse(existsSync(folder))
      }),
    ),
  )

  it.live('gives an OpenCode lead the same skills through its environment', () =>
    withStore({ alpha: skill('alpha'), beta: skill('beta') }, (skills) =>
      Effect.gen(function* () {
        const sessions = yield* Sessions
        const { task: created } = yield* task()
        yield* sessions.start({ threadId: created.threadId, agentId: 'opencode' })
        const folder = lastSession()?.options?.skills ?? ''
        assert.isTrue(folder.startsWith(join(skills.root, 'runs')), folder)
        assert.deepStrictEqual(readdirSync(folder).toSorted(), ['alpha', 'beta'])
        // The fake runs in this process, so what is read is the environment `Agents.fromRegistry` composes from this launch's
        // arguments, not one a process received: OpenCode's own config, with that folder among its skills' paths.
        const config = JSON.parse(lastSession()?.launched?.OPENCODE_CONFIG_CONTENT ?? '{}') as { skills?: { paths?: Array<string> } }
        assert.include(config.skills?.paths ?? [], folder)
        yield* sessions.stop(created.threadId)
        assert.isFalse(existsSync(folder))
      }),
    ),
  )

  it.live(
    'gives Claude Code, Codex and OpenCode leads only the skills turned on, read-only, and writes none to the home or the repository',
    () => {
      // A home of its own, so what an agent's own folders would get is seen: ~/.agents/skills, ~/.claude/skills and the like.
      const home = mkdtempSync(join(tmpdir(), 'althar-skills-home-'))
      const was = process.env.HOME
      return Effect.acquireUseRelease(
        Effect.sync(() => void (process.env.HOME = home)),
        () =>
          withStore(
            { alpha: skill('alpha'), beta: skill('beta'), gamma: skill('gamma') },
            (skills) =>
              Effect.gen(function* () {
                const sessions = yield* Sessions
                for (const agentId of ['claude-code', 'codex', 'opencode']) {
                  const { task: created } = yield* task()
                  yield* sessions.start({ threadId: created.threadId, agentId })
                  const folder = skillsFolderOf(agentId, skills.root)
                  assert.isTrue(folder.startsWith(join(skills.root, 'runs')), `${agentId}: ${folder}`)
                  // Gamma is off: not given, nor recorded as given.
                  assert.deepStrictEqual(readdirSync(folder).toSorted(), ['alpha', 'beta'], agentId)
                  assert.deepStrictEqual(
                    (yield* givenTo(created.threadId)).map(({ id }) => id),
                    ['alpha', 'beta'],
                    agentId,
                  )
                  // Read-only copies: the agent can't change what the next session is given.
                  for (const file of skillFilesUnder(folder)) assert.strictEqual(statSync(file).mode & 0o222, 0, `${agentId}: ${file}`)
                  const worktree = yield* worktreeOf(created.threadId)
                  assert.deepStrictEqual(skillFilesUnder(worktree), [], agentId)
                  yield* sessions.stop(created.threadId)
                  assert.isFalse(existsSync(folder), agentId)
                }
                // Nothing reached the home: no ~/.agents/skills, nor any agent's own skills folder.
                assert.deepStrictEqual(skillFilesUnder(home), [])
                assert.isFalse(existsSync(join(home, '.agents', 'skills')))
              }),
            ['gamma'],
          ),
        () => Effect.sync(() => void (was === undefined ? delete process.env.HOME : (process.env.HOME = was))),
      )
    },
  )

  it.live('gives a skill turned on while a lead works only to the session after', () =>
    withStore(
      { alpha: skill('alpha'), gamma: skill('gamma') },
      (skills) =>
        Effect.gen(function* () {
          const sessions = yield* Sessions
          const { task: created } = yield* task()
          yield* sessions.start({ threadId: created.threadId, agentId: 'claude-code' })
          const first = skillsFolderOf('claude-code', skills.root)
          yield* setActive(skills.root, 'gamma', true)
          // The session under way keeps what it started with.
          assert.deepStrictEqual(readdirSync(first), ['alpha'])
          assert.deepStrictEqual(
            (yield* givenTo(created.threadId)).map(({ id }) => id),
            ['alpha'],
          )
          yield* sessions.stop(created.threadId)
          yield* sessions.start({ threadId: created.threadId, agentId: 'claude-code' })
          const next = skillsFolderOf('claude-code', skills.root)
          assert.notStrictEqual(next, first)
          assert.deepStrictEqual(readdirSync(next).toSorted(), ['alpha', 'gamma'])
          assert.deepStrictEqual(
            (yield* givenTo(created.threadId)).map(({ id }) => id),
            ['alpha', 'gamma'],
          )
          yield* sessions.stop(created.threadId)
        }),
      ['gamma'],
    ),
  )

  it.live('gives the coordinator selected skills on every supported agent', () =>
    withStore({ alpha: skill('alpha') }, (skills) =>
      Effect.gen(function* () {
        const sessions = yield* Sessions
        const { project } = yield* task()
        for (const agentId of ['claude-code', 'codex', 'opencode']) {
          yield* sessions.start({ threadId: project.coordinatorThreadId, agentId })
          if (agentId === 'claude-code') {
            // A models probe of the same agent, begun in the background as the brief read the catalogue, may say its own
            // after the coordinator's: as here, where it lands last, the coordinator's session still reads as its own.
            const probes = probeMetas.length
            definition('claude-code').sessionMeta?.('reader')
            assert.strictEqual(probeMetas.length, probes + 1)
            assert.strictEqual(sessionMetas.at(-1)?.role, 'reader')
            assert.isString(sessionMetas.at(-1)?.options?.skills)
          }
          assert.isTrue(
            skillFilesUnder(skillsFolderOf(agentId, skills.root)).some((path) => path.endsWith(join('alpha', 'SKILL.md'))),
            agentId,
          )
          assert.deepStrictEqual(
            (yield* givenTo(project.coordinatorThreadId)).map(({ id }) => id),
            ['alpha'],
            agentId,
          )
          yield* sessions.stop(project.coordinatorThreadId)
        }
      }),
    ),
  )

  it('counts the coordinator, a reviewer and a review’s lead as only reading, so none is given skills; a task’s lead is', () => {
    assert.isTrue(onlyReads({ role: 'coordinator' }))
    assert.isTrue(onlyReads({ role: 'reviewer' }))
    assert.isTrue(onlyReads({ role: 'task', review: { outside: false } }))
    assert.isFalse(onlyReads({ role: 'task', review: null }))
  })

  it.live('gives a Claude Code lead none without a skills store', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const { task: created } = yield* task()
      yield* sessions.start({ threadId: created.threadId, agentId: 'claude-code' })
      assert.isUndefined(sessionMetas.at(-1)?.options?.skills)
      assert.notInclude(yield* briefOf(created.threadId), 'given you skills')
      yield* sessions.stop(created.threadId)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('gives the lead the skills that read when one install in the store does not', () =>
    withStore({ alpha: skill('alpha'), beta: skill('beta') }, (skills) =>
      Effect.gen(function* () {
        const path = join(skills.root, 'installs.json')
        const file = JSON.parse(readFileSync(path, 'utf8')) as { installs: Array<unknown> }
        writeFileSync(path, JSON.stringify({ ...file, installs: [...file.installs, { id: 'gamma', active: 'yes' }] }))
        const sessions = yield* Sessions
        const { task: created } = yield* task()
        yield* sessions.start({ threadId: created.threadId, agentId: 'claude-code' })
        assert.deepStrictEqual(
          (yield* givenTo(created.threadId)).map(({ id }) => id),
          ['alpha', 'beta'],
        )
        // The store is not written over a record it couldn't read.
        assert.include(readFileSync(path, 'utf8'), '"gamma"')
        yield* sessions.stop(created.threadId)
      }),
    ),
  )

  it.live('still starts the session, without skills, when the store is damaged, and the thread and a report say so', () =>
    withStore({ alpha: skill('alpha') }, (skills) =>
      Effect.gen(function* () {
        writeFileSync(join(skills.root, 'installs.json'), '{ not json')
        const heard: Array<Failure> = []
        yield* Effect.forkChild(Stream.runForEach((yield* Failures).events, (failure) => Effect.sync(() => void heard.push(failure))))
        yield* Effect.sleep('20 millis')
        const sessions = yield* Sessions
        const { task: created } = yield* task()
        yield* sessions.start({ threadId: created.threadId, agentId: 'claude-code' })
        assert.isUndefined(sessionMetas.at(-1)?.options?.skills)
        const said = yield* notices(created.threadId)
        const notice = said.find((one) => one.title?.endsWith('started without its skills.'))
        assert.deepInclude(notice, { severity: 'warning', description: "Althar couldn't lay them out. Its log has the details." })
        // Althar's own store not reading is not the person's to put right: it is reported, by the agent.
        yield* Effect.sleep('20 millis')
        assert.deepInclude(
          heard.find((one) => one.where === 'skills'),
          { agent: 'claude-code', name: 'SkillStoreFailed' },
        )
        yield* sessions.stop(created.threadId)
      }),
    ),
  )
})

describe('setting skills up for several leads at once', () => {
  it.live('keeps the store consistent and gives each its own run', () =>
    Effect.gen(function* () {
      const skills = yield* Effect.promise(() => makeStore({ alpha: skill('alpha'), beta: skill('beta') }))
      const claude = { id: 'claude-code', skills: { layout: 'claude-plugin', capabilities: [], via: { kind: 'meta' } } } as const
      const runs = (yield* Effect.forEach(
        Array.from({ length: 8 }, (_, at) => at),
        (at) => runSkills(skills, claude, `run-${at}`, []),
        { concurrency: 'unbounded' },
      )).flatMap((run) => (run === undefined ? [] : [run]))
      for (const run of runs) {
        assert.isTrue(existsSync(join(run.folder, 'skills', 'alpha', 'SKILL.md')))
        assert.isTrue(existsSync(join(run.folder, 'skills', 'beta', 'SKILL.md')))
      }
      assert.strictEqual(new Set(runs.map((run) => run.folder)).size, 8)
      const installs = JSON.parse(readFileSync(join(skills.root, 'installs.json'), 'utf8')) as {
        installs: Array<{ id: string; active: boolean }>
      }
      assert.deepStrictEqual(
        installs.installs.map(({ id, active }) => [id, active]),
        [
          ['alpha', true],
          ['beta', true],
        ],
      )
      yield* Effect.forEach(runs, (run) => run.release, { concurrency: 'unbounded' })
    }),
  )
})

/*
 * What a lead's agent could see, kept on its session as a line of its thread,
 * and what it loaded, on the call that did (DEV-188): what the agent says,
 * and for one that says nothing, what its folders hold.
 */

const WORKTREE = '/work/meridian'

const place = Effect.gen(function* () {
  const sessions = yield* Sessions
  const { project, task: created } = yield* task()
  const sessionId = yield* sessions.start({ threadId: created.threadId, agentId: 'codex' })
  yield* until(turns(created.threadId), (rows) => rows[0]?.state === 'completed')
  return { projectId: project.projectId as ProjectId, threadId: created.threadId, sessionId, folders: [WORKTREE], lead: 'Codex' }
})

const seen = (...names: ReadonlyArray<string>): SessionEvent => ({
  _tag: 'SkillsSeen',
  skills: names.map((name) => ({
    name,
    path: name.startsWith('repo') ? `${WORKTREE}/.agents/skills/${name}/SKILL.md` : `/h/.agents/skills/${name}/SKILL.md`,
  })),
})

const lines = (threadId: string) =>
  Effect.map(items(threadId), (rows) =>
    rows.filter((row) => row.kind === 'notice' && row.content.role === 'skills').map((row) => row.content),
  )

const toolContent = (threadId: string, toolCallId: string) =>
  Effect.map(items(threadId), (rows) => rows.find((row) => row.toolCallId === toolCallId)?.content)

describe('what the composer’s `/` lists (DEV-276)', () => {
  it.live('keeps the skills among the commands an agent says as it kept them said alone, and nothing where it says none are', () =>
    Effect.gen(function* () {
      const where = yield* place
      const record = recorder(where)
      yield* record.record({ _tag: 'CommandsSeen', commands: [{ name: 'init', said: '/init', skill: false }] })
      assert.isEmpty(yield* lines(where.threadId))
      yield* record.record({
        _tag: 'CommandsSeen',
        commands: [{ name: 'mine', said: '$mine', skill: true }],
        skills: [{ name: 'mine', path: '/h/.agents/skills/mine/SKILL.md' }],
      })
      assert.strictEqual((yield* lines(where.threadId))[0]?.title, 'Codex could see a skill')
    }).pipe(Effect.provide(runtime())),
  )

  it('lists an agent’s folder skills beside what it says where it never says which are skills, and none turned off or passed on as words', () => {
    const found = [
      { name: 'review', said: '/review', description: 'Review the change', skill: true },
      { name: 'mine', said: '/mine', skill: true },
      { name: 'off', said: '/off', skill: true },
    ]
    const said = [
      { name: 'init', said: '/init', skill: false },
      { name: 'review', said: '/review', skill: false },
    ]
    const turnedOff = new Set(['off'])
    // OpenCode 2.x says its own commands and none of its skills, 1.x its skills as commands: its folders say which are.
    assert.deepStrictEqual(listedCommands(said, found, { readsFolders: true, passesOn: false, turnedOff }), [
      { name: 'init', said: '/init', skill: false },
      { name: 'review', said: '/review', description: 'Review the change', skill: true },
      { name: 'mine', said: '/mine', skill: true },
    ])
    assert.deepStrictEqual(listedCommands([], found, { readsFolders: true, passesOn: false, turnedOff }), [
      { name: 'review', said: '/review', description: 'Review the change', skill: true },
      { name: 'mine', said: '/mine', skill: true },
    ])
    // An agent that says which are is taken at its word, its folders unread.
    assert.deepStrictEqual(listedCommands(said, found, { readsFolders: false, passesOn: false, turnedOff }), said)
    // Before it says, its folders.
    assert.deepStrictEqual(
      listedCommands(undefined, found, { readsFolders: false, passesOn: false, turnedOff }).map((one) => one.name),
      ['review', 'mine'],
    )
    // Where a message's `/` goes to it as words, its own commands would run nothing: only its skills are listed.
    assert.deepStrictEqual(
      listedCommands(said, found, { readsFolders: false, passesOn: true, turnedOff: new Set() }).map((one) => one.name),
      [],
    )
  })

  it('tells a window watching that an agent said its commands again, and nothing of what they are', () => {
    assert.deepStrictEqual(
      watchedOf({
        _tag: 'Agent',
        threadId: 'th',
        event: { _tag: 'CommandsSeen', commands: [{ name: 'init', said: '/init', skill: false }] },
      }),
      { _tag: 'Commands', threadId: 'th' },
    )
  })

  it.live('lists the skills in the folders an agent reads before it has said what it has, named as it names them', () =>
    Effect.gen(function* () {
      const home = mkdtempSync(join(tmpdir(), 'althar-picks-'))
      mkdirSync(join(home, 'mine'), { recursive: true })
      writeFileSync(join(home, 'mine', 'SKILL.md'), '---\nname: mine\ndescription: Mine, in a line.\n---\n')
      // Where each keeps the person's, as its entry in the registry says: here, one folder of them.
      const keeping = (entry: AgentEntry): AgentEntry => ({ ...entry, definition: { ...entry.definition, skillsKeptIn: () => [home] } })
      const agents = Layer.effect(
        Agents,
        Effect.gen(function* () {
          const all = yield* Agents
          return Agents.of({ list: all.list.map(keeping), get: (id) => Effect.map(all.get(id), keeping) })
        }),
      ).pipe(Layer.provide(fakeAgents()))
      return yield* Effect.gen(function* () {
        const where = yield* place
        const queries = yield* Queries
        const codex = yield* queries.agentCommands(where.threadId, 'codex')
        assert.deepStrictEqual(codex, {
          started: true,
          said: false,
          commands: [{ name: 'mine', said: '$mine', description: 'Mine, in a line.', skill: true }],
        })
        // Another agent than the one holding the thread hasn't started there.
        assert.deepStrictEqual(yield* queries.agentCommands(where.threadId, 'claude-code'), {
          started: false,
          said: false,
          commands: [{ name: 'mine', said: '/mine', description: 'Mine, in a line.', skill: true }],
        })
      }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { agents })))))
    }),
  )
})

describe('what a lead could see', () => {
  it.live('says it once, whose each skill is, and changes it as the agent says more', () =>
    Effect.gen(function* () {
      const where = yield* place
      const record = recorder(where)
      yield* record.record(seen('mine', 'repo-ours'))
      assert.deepStrictEqual(yield* lines(where.threadId), [
        {
          source: 'runtime',
          severity: 'info',
          role: 'skills',
          lead: 'Codex',
          title: 'Codex could see 2 skills',
          skills: [
            { name: 'mine', path: '/h/.agents/skills/mine/SKILL.md', from: 'person' },
            { name: 'repo-ours', path: `${WORKTREE}/.agents/skills/repo-ours/SKILL.md`, from: 'repository' },
          ],
        },
      ])
      yield* record.record(seen('mine', 'repo-ours'))
      assert.strictEqual((yield* lines(where.threadId)).length, 1)
      yield* record.record(seen('mine'))
      const [changed, ...rest] = yield* lines(where.threadId)
      assert.strictEqual(changed?.title, 'Codex could see a skill')
      assert.isEmpty(rest)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('writes its line once, however often the agent says the same again', () =>
    Effect.gen(function* () {
      const where = yield* place
      const record = recorder(where)
      for (let again = 0; again < 3; again++) yield* record.record(seen('mine'))
      const sql = yield* SqlClient.SqlClient
      const kept = yield* sql<{ revision: number }>`
        SELECT revision FROM thread_items WHERE thread_id = ${where.threadId} AND kind = 'notice' AND json_extract(content, '$.role') = 'skills'`
      assert.deepStrictEqual(kept, [{ revision: 1 }])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('knows the repository by its real path too, as an agent may say a skill under it', () =>
    Effect.gen(function* () {
      const where = yield* place
      const real = realpathSync(mkdtempSync(join(tmpdir(), 'althar-skills-real-')))
      const linked = join(mkdtempSync(join(tmpdir(), 'althar-skills-link-')), 'worktree')
      symlinkSync(real, linked)
      yield* recorder({ ...where, folders: [linked] }).record({
        _tag: 'SkillsSeen',
        skills: [{ name: 'ours', path: join(real, '.agents/skills/ours/SKILL.md') }],
      })
      assert.deepInclude((yield* lines(where.threadId))[0], {
        skills: [{ name: 'ours', path: join(real, '.agents/skills/ours/SKILL.md'), from: 'repository' }],
      })
    }).pipe(Effect.provide(runtime())),
  )

  it.live('stays quiet where it could see none, and a later session that could see the same', () =>
    Effect.gen(function* () {
      const where = yield* place
      yield* recorder(where).record(seen())
      assert.isEmpty(yield* lines(where.threadId))
      yield* recorder(where).record(seen('mine'))
      // A restart starts another session on the same thread, which could see what it could.
      const sql = yield* SqlClient.SqlClient
      const another = `sess_${'0'.repeat(32)}`
      yield* sql`INSERT INTO provider_sessions (id, project_id, thread_id, agent_id, account_id, controller_generation, state, started_at)
        SELECT ${another}, project_id, thread_id, agent_id, account_id, controller_generation, 'lost', started_at FROM provider_sessions WHERE id = ${where.sessionId}`
      yield* recorder({ ...where, sessionId: another }).record(seen('mine'))
      assert.strictEqual((yield* lines(where.threadId)).length, 1)
      // Another agent took it over and could see less: that is news, in a line of its own.
      yield* recorder({ ...where, sessionId: another, lead: 'OpenCode' }).record(seen())
      assert.deepStrictEqual(
        (yield* lines(where.threadId)).map((line) => line.title),
        ['Codex could see a skill', 'OpenCode could see no skills'],
      )
    }).pipe(Effect.provide(runtime())),
  )

  it.live('says what a lead could see once across sessions, and later only which names changed', () =>
    Effect.gen(function* () {
      const where = yield* place
      const sql = yield* SqlClient.SqlClient
      const session = (n: number) =>
        Effect.gen(function* () {
          const id = `sess_${String(n).repeat(32)}`
          yield* sql`INSERT INTO provider_sessions (id, project_id, thread_id, agent_id, account_id, controller_generation, state, started_at)
            SELECT ${id}, project_id, thread_id, agent_id, account_id, controller_generation, 'lost', started_at FROM provider_sessions WHERE id = ${where.sessionId}`
          return { ...where, sessionId: id }
        })
      yield* recorder(where).record(seen('a', 'b'))
      const second = yield* session(1)
      yield* recorder(second).record(seen('a', 'b'))
      const third = yield* session(2)
      yield* recorder(third).record(seen('b', 'a'))
      assert.deepStrictEqual(
        (yield* lines(where.threadId)).map((line) => line.title),
        ['Codex could see 2 skills'],
      )
      // A fourth hears of one more, after a shorter list at first: one short line, naming it.
      const fourth = yield* session(3)
      yield* recorder(fourth).record(seen('a'))
      yield* recorder(fourth).record(seen('a', 'b', 'deploy'))
      assert.deepStrictEqual(
        (yield* lines(where.threadId)).map((line) => line.title),
        ['Codex could see 2 skills', 'Codex can now also see deploy'],
      )
      // The same names, spelled with another path, give no line but the marks follow the newest spelling.
      const spelled = yield* session(7)
      yield* recorder(spelled).record({
        _tag: 'SkillsSeen',
        skills: ['a', 'b', 'deploy'].map((name) => ({ name, path: `/other/${name}/SKILL.md` })),
      })
      yield* recorder(spelled).record({
        _tag: 'ToolCall',
        toolCallId: 'moved',
        title: 'moved',
        kind: 'read',
        status: 'completed',
        locations: [{ path: '/other/a/SKILL.md' }],
      })
      assert.deepStrictEqual((yield* toolContent(where.threadId, 'moved'))?.skill, { names: ['a'], reported: false })
      // One that hears of less says what it no longer sees; its own line is changed, not added to, as it hears more.
      const fifth = yield* session(4)
      yield* recorder(fifth).record(seen('a'))
      yield* recorder(fifth).record(seen('a', 'b'))
      assert.deepStrictEqual(
        (yield* lines(where.threadId)).map((line) => [line.title, line.hidden === true]),
        [
          ['Codex could see 2 skills', false],
          ['Codex can now also see deploy', false],
          ['Codex no longer sees deploy', false],
        ],
      )
      // And one that lets it go again, ending where the thread said, leaves no line to show.
      const sixth = yield* session(5)
      yield* recorder(sixth).record(seen('a', 'b', 'deploy'))
      yield* recorder(sixth).record(seen('a', 'b'))
      assert.strictEqual((yield* lines(where.threadId)).filter((line) => line.hidden !== true).length, 3)
      // After that hidden line, a session spelling the same names with other paths still gets its marks.
      const seventh = yield* session(8)
      yield* recorder(seventh).record({
        _tag: 'SkillsSeen',
        skills: ['a', 'b'].map((name) => ({ name, path: `/moved/${name}/SKILL.md` })),
      })
      yield* recorder(seventh).record({
        _tag: 'ToolCall',
        toolCallId: 'moved-again',
        title: 'moved again',
        kind: 'read',
        status: 'completed',
        locations: [{ path: '/moved/a/SKILL.md' }],
      })
      assert.deepStrictEqual((yield* toolContent(where.threadId, 'moved-again'))?.skill, { names: ['a'], reported: false })
    }).pipe(Effect.provide(runtime())),
  )

  it.live("keeps nothing for what isn't a lead, and leaves it out of what a next agent reads", () =>
    Effect.gen(function* () {
      const { lead: _lead, ...notLead } = yield* place
      yield* recorder(notLead).record(seen('mine'))
      assert.isEmpty(yield* lines(notLead.threadId))
      yield* recorder({ ...notLead, lead: 'Codex' }).record(seen('mine'))
      assert.notInclude(JSON.stringify(yield* transcript(notLead.threadId, 100_000)), 'could see')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('reads the folders of an agent that says nothing itself', () =>
    Effect.gen(function* () {
      const folder = mkdtempSync(join(tmpdir(), 'althar-skills-'))
      mkdirSync(join(folder, 'found'))
      writeFileSync(join(folder, 'found', 'SKILL.md'), '---\nname: found\ndescription: A fixture.\n---\n')
      const reading = (entry: AgentEntry): AgentEntry => ({ ...entry, definition: { ...entry.definition, skillFolders: () => [folder] } })
      const agents = Layer.effect(
        Agents,
        Effect.gen(function* () {
          const all = yield* Agents
          return Agents.of({ list: all.list.map(reading), get: (id) => Effect.map(all.get(id), reading) })
        }),
      ).pipe(Layer.provide(fakeAgents()))
      return yield* Effect.gen(function* () {
        const { task: created } = yield* task()
        yield* (yield* Sessions).start({ threadId: created.threadId, agentId: 'opencode' })
        yield* until(lines(created.threadId), (rows) => rows.length > 0)
        assert.deepInclude((yield* lines(created.threadId))[0], {
          title: 'Fake opencode could see a skill',
          skills: [{ name: 'found', path: join(folder, 'found', 'SKILL.md'), from: 'person' }],
        })
      }).pipe(Effect.provide(runtime(':memory:', {}, { agents })))
    }),
  )
})

describe('an OpenCode in a Flatpak', () => {
  const configOf = (out: boolean) => {
    const definition = agents.opencode
    const transport = Agents.fromRegistry((entry) =>
      entry.id !== definition.id
        ? entry
        : { ...entry, launch: (node) => ({ ...entry.launch(node), ...(out ? { onDevice: () => ({ command: 'out', args: [] }) } : {}) }) },
    ).list.find((entry) => entry.definition.id === definition.id)?.transport
    const made = transport?.(tmpdir())
    return made?._tag === 'Process' ? JSON.parse(made.spec.env?.OPENCODE_CONFIG_CONTENT ?? '{}') : undefined
  }

  it.live("has the person's folder read for what it could see, where it runs inside", () => {
    const before = process.env.FLATPAK_ID
    const asked: Array<boolean | undefined> = []
    const reading = (entry: AgentEntry): AgentEntry => ({
      ...entry,
      definition: {
        ...entry.definition,
        skillFolders: ({ inSandbox }) => {
          asked.push(inSandbox)
          return []
        },
      },
    })
    const fake = Layer.effect(
      Agents,
      Effect.gen(function* () {
        const all = yield* Agents
        return Agents.of({ list: all.list.map(reading), get: (id) => Effect.map(all.get(id), reading) })
      }),
    ).pipe(Layer.provide(fakeAgents()))
    return Effect.gen(function* () {
      process.env.FLATPAK_ID = 'dev.althar.app'
      const { task: created } = yield* task()
      yield* (yield* Sessions).start({ threadId: created.threadId, agentId: 'opencode' })
      yield* until(
        Effect.sync(() => asked),
        (seen) => seen.length > 0,
      )
      assert.deepStrictEqual(asked, [true])
    }).pipe(
      Effect.provide(runtime(':memory:', {}, { agents: fake })),
      Effect.ensuring(
        Effect.sync(() => {
          if (before === undefined) delete process.env.FLATPAK_ID
          else process.env.FLATPAK_ID = before
        }),
      ),
    )
  })

  it("is told of the person's folder where it runs inside, and only there", () => {
    const before = process.env.FLATPAK_ID
    process.env.FLATPAK_ID = 'dev.althar.app'
    try {
      assert.deepStrictEqual(configOf(false).skills, { paths: [join(homedir(), '.config', 'opencode', 'skills')] })
      assert.isUndefined(configOf(true).skills)
      delete process.env.FLATPAK_ID
      assert.isUndefined(configOf(false).skills)
    } finally {
      if (before === undefined) delete process.env.FLATPAK_ID
      else process.env.FLATPAK_ID = before
    }
  })
})

describe('a skill loaded', () => {
  it.live('is what the agent said, kept when its name is cut from the input', () =>
    Effect.gen(function* () {
      const where = yield* place
      const record = recorder(where)
      yield* record.record({ _tag: 'ToolCall', toolCallId: 'c', title: 'Load skill', kind: 'other', status: 'pending' })
      yield* record.record({
        _tag: 'ToolCallUpdate',
        toolCallId: 'c',
        title: 'Load skill: mine',
        rawInput: { skill: 'mine' },
        skill: 'mine',
      })
      yield* record.record({ _tag: 'ToolCallUpdate', toolCallId: 'c', status: 'completed' })
      assert.deepInclude(yield* toolContent(where.threadId, 'c'), { status: 'completed', skill: { names: ['mine'], reported: true } })
    }).pipe(Effect.provide(runtime())),
  )

  it.live('is a read of the file of a skill the agent listed, for an agent with no word for it', () =>
    Effect.gen(function* () {
      const where = yield* place
      const record = recorder(where)
      yield* record.record(seen('mine', 'repo-ours'))
      const call = (toolCallId: string, kind: 'read' | 'execute' | 'edit', fields: object): SessionEvent => ({
        _tag: 'ToolCall',
        toolCallId,
        title: toolCallId,
        kind,
        status: 'completed',
        ...fields,
      })
      const onIt = (toolCallId: string) => Effect.map(toolContent(where.threadId, toolCallId), (content) => content?.skill)
      const read = (names: ReadonlyArray<string>) => ({ names, reported: false })

      // As Codex read one: a file read, and shell commands, by the whole path or from the repository.
      yield* record.record(call('file', 'read', { locations: [{ path: '/h/.agents/skills/mine/SKILL.md' }] }))
      assert.deepStrictEqual(yield* onIt('file'), read(['mine']))
      yield* record.record(
        call('two', 'execute', {
          rawInput: { command: `/bin/bash -lc 'cat /h/.agents/skills/mine/SKILL.md && cat .agents/skills/repo-ours/SKILL.md'` },
        }),
      )
      assert.deepStrictEqual(yield* onIt('two'), read(['mine', 'repo-ours']))

      // Under way or failed, it hasn't read it; nor has what only names one, or a skill it never listed.
      yield* record.record({
        ...call('failed', 'read', { locations: [{ path: '/h/.agents/skills/mine/SKILL.md' }] }),
        status: 'failed',
      } as SessionEvent)
      yield* record.record(call('named', 'execute', { rawInput: { command: 'rm /h/.agents/skills/mine/SKILL.md' } }))
      yield* record.record(call('other', 'read', { locations: [{ path: '/elsewhere/SKILL.md' }] }))
      yield* record.record(call('edit', 'edit', { locations: [{ path: '/h/.agents/skills/mine/SKILL.md' }] }))
      for (const id of ['failed', 'named', 'other', 'edit']) assert.isUndefined(yield* onIt(id), id)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('is nothing where nothing was listed: Althar invents none', () =>
    Effect.gen(function* () {
      const where = yield* place
      yield* recorder(where).record({
        _tag: 'ToolCall',
        toolCallId: 'c',
        title: 'c',
        kind: 'read',
        status: 'completed',
        locations: [{ path: join(homedir(), '.agents/skills/mine/SKILL.md') }],
      })
      assert.isUndefined((yield* toolContent(where.threadId, 'c'))?.skill)
    }).pipe(Effect.provide(runtime())),
  )
})

describe('the skills the window lists', () => {
  const listed = (config: NonNullable<RuntimeOptions['skills']>) => listSkills(config).pipe(Effect.provide(failuresLayer))

  it.live('says what each skill’s own SKILL.md says, and no licence where it names none', () =>
    Effect.gen(function* () {
      const store = yield* Effect.promise(() =>
        makeStore({
          alpha: { 'SKILL.md': '---\nname: alpha\ndescription: Use when testing alpha.\nlicense: MIT\n---\nDo alpha.\n' },
          beta: skill('beta'),
        }),
      )
      const list = yield* listed(store)
      assert.deepStrictEqual(
        list.skills.map((one) => [one.id, one.description, one.license, 'problem' in one ? one.problem : null]),
        [
          ['alpha', 'Use when testing alpha.', 'MIT', null],
          ['beta', 'Use when testing beta.', null, null],
        ],
      )
    }),
  )

  it.live('lists an install whose record doesn’t read, given to no run, and the rest as they are', () =>
    Effect.gen(function* () {
      const store = yield* Effect.promise(() => makeStore({ alpha: skill('alpha') }))
      const path = join(store.root, 'installs.json')
      const file = JSON.parse(readFileSync(path, 'utf8')) as { installs: Array<unknown> }
      writeFileSync(path, JSON.stringify({ ...file, installs: [...file.installs, { id: 'gamma', active: 'yes' }] }))
      const list = yield* listed(store)
      assert.deepStrictEqual(
        list.skills.map((one) => [one.id, one.active, one.license, 'problem' in one ? one.problem : null]),
        [
          ['alpha', true, null, null],
          ['gamma', false, null, "Althar can't read what it keeps of this skill, so runs aren't given it."],
        ],
      )
    }),
  )

  it.live('gives no skills to an agent with no way to be given them', () =>
    Effect.gen(function* () {
      const store = yield* Effect.promise(() => makeStore({ alpha: skill('alpha') }))
      assert.isUndefined(yield* runSkills(store, { id: 'claude-code', skills: null }, 'run-1', []))
    }),
  )
})

describe('the skills this computer offers a workspace', () => {
  it.live('are those added from GitHub and kept on, each at the commit and with the files approved here', () => {
    const root = mkdtempSync(join(tmpdir(), 'althar-skills-own-'))
    return Effect.gen(function* () {
      const hash = yield* Effect.promise(async () => {
        await install(root, 'own-folder', skill('own-folder'))
        const hash = await run(putObject(root, tree(skill('frontend-design'))))
        const fromGitHub = (id: string, active: boolean) => ({
          id,
          source: 'github' as const,
          treeHash: hash,
          review: 'reviewed' as const,
          active,
          repo: 'anthropics/skills',
          subpath: `skills/${id}`,
          ref: 'main',
          sha: 'a'.repeat(40),
        })
        let installs = await run(readInstalls(root))
        installs = withInstall(installs, fromGitHub('frontend-design', true))
        installs = withInstall(installs, fromGitHub('turned-off', false))
        await run(writeInstalls(root, installs))
        return hash
      })
      // With the hash of its files as approved here, which the workspace's must match before it is approved there.
      assert.deepStrictEqual(yield* ownSkills, [
        { name: 'frontend-design', repo: 'anthropics/skills', subpath: 'skills/frontend-design', sha: 'a'.repeat(40), treeHash: hash },
      ])
    }).pipe(Effect.provide(runtime(':memory:', {}, { skills: { root } })))
  })

  it.live('are none where this runtime keeps no store', () =>
    Effect.gen(function* () {
      assert.deepStrictEqual(yield* ownSkills, [])
    }).pipe(Effect.provide(runtime(':memory:', {}, {}))),
  )
})

describe('the skills Althar used to ship', () => {
  /** The store of an older Althar: two of its own skills (one on), the catalog's hash, and one the person added from GitHub. */
  const olderStore = async () => {
    const root = mkdtempSync(join(tmpdir(), 'althar-skills-older-'))
    const hashes = {
      shipped: await Effect.runPromise(putObject(root, tree(skill('shipped')))),
      unused: await Effect.runPromise(putObject(root, tree(skill('unused')))),
      mine: await Effect.runPromise(putObject(root, tree(skill('mine')))),
    }
    writeFileSync(
      join(root, 'installs.json'),
      JSON.stringify({
        version: 1,
        catalog: 'c'.repeat(64),
        installs: [
          {
            id: 'mine',
            source: 'github',
            repo: 'o/r',
            sha: 'a'.repeat(40),
            subpath: 'skills/mine',
            ref: 'main',
            treeHash: hashes.mine,
            review: 'reviewed',
            active: true,
          },
          { id: 'shipped', source: 'althar-default', treeHash: hashes.shipped, review: 'default', active: true },
          { id: 'unused', source: 'althar-default', treeHash: hashes.unused, review: 'default', active: false },
        ],
      }),
    )
    return { root, hashes }
  }

  it.live('come out of the person’s store on the first start, so a run is given only what they added', () =>
    Effect.gen(function* () {
      const { root, hashes } = yield* Effect.promise(olderStore)
      yield* Effect.gen(function* () {
        // The runtime was built over the older store: the first start took them out.
        const file = JSON.parse(readFileSync(join(root, 'installs.json'), 'utf8')) as { catalog?: string; installs: Array<{ id: string }> }
        assert.deepStrictEqual(
          file.installs.map(({ id }) => id),
          ['mine'],
        )
        assert.isUndefined(file.catalog)
        assert.isFalse(existsSync(join(root, 'objects', hashes.shipped)))
        assert.isFalse(existsSync(join(root, 'objects', hashes.unused)))
        assert.isTrue(existsSync(join(root, 'objects', hashes.mine)))
        const sessions = yield* Sessions
        const { task: created } = yield* task()
        yield* sessions.start({ threadId: created.threadId, agentId: 'claude-code' })
        assert.deepStrictEqual(readdirSync(skillsFolderOf('claude-code', root)), ['mine'])
        assert.deepStrictEqual(
          (yield* givenTo(created.threadId)).map(({ id }) => id),
          ['mine'],
        )
        yield* sessions.stop(created.threadId)
        const list = yield* listSkills({ root }).pipe(Effect.provide(failuresLayer))
        assert.deepStrictEqual(
          list.skills.map((one) => [one.id, one.source, one.active]),
          [['mine', 'github', true]],
        )
      }).pipe(Effect.provide(runtime(':memory:', {}, { skills: { root } }).pipe(Layer.provideMerge(failuresLayer))))
    }),
  )

  // Windows has no read-only folder by mode, and root ignores it.
  it.live.skipIf(process.platform === 'win32')(
    'are left out of the list even where the store could not be changed, and the start still goes on',
    () =>
      Effect.gen(function* () {
        const { root } = yield* Effect.promise(olderStore)
        // Unwritable: the folder holding installs.json is read-only, so the first start cannot rewrite it.
        const { chmodSync } = yield* Effect.promise(() => import('node:fs'))
        chmodSync(root, 0o555)
        yield* Effect.gen(function* () {
          const list = yield* listSkills({ root }).pipe(Effect.provide(failuresLayer))
          assert.deepStrictEqual(
            list.skills.map((one) => one.id),
            ['mine'],
          )
          assert.include(readFileSync(join(root, 'installs.json'), 'utf8'), 'althar-default')
        }).pipe(
          Effect.provide(runtime(':memory:', {}, { skills: { root } }).pipe(Layer.provideMerge(failuresLayer))),
          Effect.ensuring(Effect.sync(() => chmodSync(root, 0o755))),
        )
      }),
  )
})
