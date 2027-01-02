import { createHash } from 'node:crypto'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { script } from '@althar/provider-adapters/testing'
import { Effect } from 'effect'

import { startupProfile } from '../../../../apps/desktop/e2e/startupProfile'
import { type Home, homeOn } from './home'
import { processRuntime } from './processRuntime'
import { indexed } from '../scenario/tables'
import { typescript } from './programs'
import { scriptServer } from './scriptServer'

/** The day before a scenario's, so what a run makes is told from what its seed had by the time alone. */
const DAY_BEFORE = '2026-11-30T09:00:00.000Z'

/** The TypeScript runtime on a home, the day before a scenario's, until the scope closes. */
const openedOn = (home: Home, ids: string) =>
  Effect.gen(function* () {
    const { path } = yield* scriptServer(script({}))
    return yield* processRuntime({ program: typescript(), home, start: { clock: DAY_BEFORE, ids }, script: path })
  })

/**
 * Says its cards are read as far as its record goes, once it has settled. They are, but the runtime writes how far only
 * every few seconds: a profile closed sooner would say more or less by how fast its machine is.
 */
const readWhole = (profile: string) => {
  const db = new DatabaseSync(join(profile, 'althar.sqlite'), { timeout: 5_000 })
  try {
    db.exec('UPDATE board_cards_as_of SET cursor = (SELECT coalesce(max(cursor), 0) FROM change_log)')
  } finally {
    db.close()
  }
}

/** A profile the TypeScript runtime made and closed, with nothing in it. */
export const freshProfile = (): Promise<string> =>
  Effect.runPromise(
    Effect.scoped(
      Effect.gen(function* () {
        const home = homeOn(undefined, DAY_BEFORE)
        const runtime = yield* openedOn(home, 'fresh')
        yield* runtime.settled
        yield* Effect.sync(() => readWhole(home.profile))
        yield* runtime.stop
        return home.profile
      }),
    ),
  )

/**
 * Each task made, and settled where it is, a second after the one before it. They are all made at one moment, and their order on a
 * board then goes by ids nobody chose: a read that names one by its place would find now a settled one there, now an open one.
 */
const inOrder = (profile: string) => {
  const db = new DatabaseSync(join(profile, 'althar.sqlite'))
  const after = (time: string) => `strftime('%Y-%m-%dT%H:%M:%fZ', ${time}, '+' || rowid || ' seconds')`
  try {
    db.exec(`UPDATE tasks SET created_at = ${after('created_at')}, settled_at = ${after('settled_at')}`)
  } finally {
    db.close()
  }
}

/** 24 projects, 1,200 tasks and their threads, 48 of the tasks open (startupProfile.ts), once the TypeScript runtime opened it. */
export const startupOpened = (folder: string): Promise<string> =>
  Effect.runPromise(
    Effect.scoped(
      Effect.gen(function* () {
        const profile = yield* Effect.promise(() => startupProfile(folder))
        inOrder(profile)
        const home = homeOn(profile, DAY_BEFORE)
        const runtime = yield* openedOn(home, 'startup')
        yield* runtime.settled
        yield* Effect.promise(() => indexed(home.profile))
        yield* Effect.sync(() => readWhole(home.profile))
        yield* runtime.stop
        return home.profile
      }),
    ),
  )

/** What a project's coordinator would have kept of it, written beside the runtime since no agent runs here: three notes, the last one dropped. */
const noted = (profile: string, projectId: string) => {
  const db = new DatabaseSync(join(profile, 'althar.sqlite'))
  try {
    const note = db.prepare(
      `INSERT INTO project_notes (id, project_id, body, created_by_actor_id, created_at, dropped_by_actor_id, dropped_at)
        SELECT ?, ?, ?, id, ?, iif(?, id, NULL), iif(?, ?, NULL) FROM actors WHERE kind = 'person'`,
    )
    for (const [at, body] of ['Amounts are in cents.', 'The book closes on Fridays.', 'Nothing is paid by card.'].entries()) {
      const id = `note_${createHash('sha256').update(`opened:${at}`).digest('hex').slice(0, 32)}`
      const dropped = at === 2 ? 1 : 0
      note.run(id, projectId, body, DAY_BEFORE, dropped, dropped, DAY_BEFORE)
    }
  } finally {
    db.close()
  }
}

/** A canvas its coordinator would have published there, at its third version, the first of them never opened. */
const drawn = (profile: string, projectId: string) => {
  const db = new DatabaseSync(join(profile, 'althar.sqlite'))
  try {
    const id = `cnv_${createHash('sha256').update('opened:canvas').digest('hex').slice(0, 32)}`
    const coordinator = `(SELECT id FROM actors WHERE kind = 'person')`
    db.prepare(
      `INSERT INTO canvases (id, project_id, name, title, kind, created_by_actor_id, created_at)
        VALUES (?, ?, 'cents', 'What a cent is', 'markdown', ${coordinator}, ?)`,
    ).run(id, projectId, DAY_BEFORE)
    const version = db.prepare(
      `INSERT INTO canvas_versions (canvas_id, number, base, manifest, entry, entry_sha256, kind, title, files, bytes, actor_id, thread_id, created_at)
        SELECT ?, ?, ?, ?, 'cents.md', ?, 'markdown', 'What a cent is', 1, 12, ${coordinator}, id, ?
        FROM threads WHERE project_id = ? AND kind = 'coordinator'`,
    )
    for (const number of [1, 2, 3]) {
      const held = createHash('sha256').update(`opened:canvas:${number}`).digest('hex')
      version.run(id, number, number === 1 ? null : number - 1, held, held, DAY_BEFORE, projectId)
    }
  } finally {
    db.close()
  }
}

/** The person's own presets there, by name: one for every project and one kept to its first, each saved from a task of it. */
export const SAVED_PRESETS = { everywhere: 'pst_everywhere', kept: 'pst_kept' } as const

/** Those presets, which no call that is asked here gives the ids of. */
const presets = (profile: string, projectId: string) => {
  const db = new DatabaseSync(join(profile, 'althar.sqlite'))
  try {
    const preset = db.prepare(
      `INSERT INTO presets (id, name, parts, project_id, from_task_id, created_at, updated_at)
        SELECT ?, ?, ?, iif(?, project_id, NULL), id, ?, ? FROM tasks WHERE project_id = ? AND title = 'Page on failure'`,
    )
    const parts = JSON.stringify({ folder: 'worktree', checked: 'none', shelf: 'board', lead: null, reviewer: null, brief: '' })
    preset.run(SAVED_PRESETS.everywhere, 'Everywhere', parts, 0, DAY_BEFORE, DAY_BEFORE, projectId)
    preset.run(SAVED_PRESETS.kept, 'Kept', parts, 1, DAY_BEFORE, DAY_BEFORE, projectId)
  } finally {
    db.close()
  }
}

/**
 * A profile the TypeScript runtime opened, filled a little and closed: two projects, one of two repositories, tasks that
 * are open, abandoned and set aside, notes, a canvas and two presets. A scenario of
 * what needs no git of its own starts from it: the projects and tasks it acts on are there. Its folders are beside it, as its record names them, and go with it into each run (home.ts).
 */
export const openedProfile = (): Promise<string> =>
  Effect.runPromise(
    Effect.scoped(
      Effect.gen(function* () {
        const home = homeOn(undefined, DAY_BEFORE)
        const runtime = yield* openedOn(home, 'opened')
        const client = yield* runtime.connect()
        let commands = 0
        /** The next command's id, the same each time the profile is made. */
        const commandId = () => `cmd_${createHash('sha256').update(`opened:${++commands}`).digest('hex').slice(0, 32)}` as never
        const project = (repository: string, name: string) =>
          Effect.gen(function* () {
            const { grant } = yield* client.GrantWorkspaceFolder({ path: home.repository(repository) })
            return yield* client.OpenProject({ commandId: commandId(), grant, name })
          })
        const task = (projectId: string, title: string) =>
          Effect.gen(function* () {
            const made = yield* client.CreateTask({ commandId: commandId(), projectId, title })
            yield* runtime.ask({ do: 'advance', ms: 60_000 })
            yield* runtime.settled
            return made.id
          })
        const ledger = yield* project('ledger', 'Ledger')
        yield* task(ledger.id, 'Round to the cent')
        yield* task(ledger.id, 'Page on failure')
        yield* client.AbandonTask({ commandId: commandId(), taskId: yield* task(ledger.id, 'Import the old book') })
        yield* client.ShelveTask({ commandId: commandId(), taskId: yield* task(ledger.id, 'What a cent is'), shelf: 'scratch' })
        const site = yield* project('site', 'The site')
        yield* task(site.id, 'A dark page')
        const { grant } = yield* client.GrantWorkspaceFolder({ path: home.repository('reports') })
        yield* client.AddRepositories({ commandId: commandId(), projectId: ledger.id, grant })
        yield* runtime.settled
        yield* Effect.promise(() => indexed(home.profile))
        yield* Effect.sync(() => readWhole(home.profile))
        yield* runtime.stop
        noted(home.profile, ledger.id)
        drawn(home.profile, ledger.id)
        presets(home.profile, ledger.id)
        return home.profile
      }),
    ),
  )

/**
 * A profile written into beside the runtime, opened once more by the TypeScript one: with no word of how far its cards were
 * read, each is worked out again, so every one kept says what its record does now.
 */
export const lookedAtAgain = (profile: string, ids: string): Promise<string> =>
  Effect.runPromise(
    Effect.scoped(
      Effect.gen(function* () {
        const db = new DatabaseSync(join(profile, 'althar.sqlite'))
        db.exec('UPDATE board_cards_as_of SET cursor = 0')
        db.close()
        const home = homeOn(profile, DAY_BEFORE)
        const runtime = yield* openedOn(home, ids)
        const client = yield* runtime.connect()
        for (const project of (yield* client.ListProjects()).projects) yield* client.GetBoard({ projectId: project.id })
        yield* runtime.settled
        yield* Effect.promise(() => indexed(home.profile))
        yield* Effect.sync(() => readWhole(home.profile))
        yield* runtime.stop
        return home.profile
      }),
    ),
  )
