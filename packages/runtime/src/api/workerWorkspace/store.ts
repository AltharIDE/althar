import { randomUUID } from 'node:crypto'
import { lstat } from 'node:fs/promises'
import { join } from 'node:path'
import { DatabaseSync, type SQLInputValue, type SQLOutputValue, type StatementSync } from 'node:sqlite'
import { Clock, Effect, Schedule } from 'effect'

import {
  AgentRunOutcome,
  DiagnosticOutcome,
  validWorkerProtocolId,
  type DiagnosticOffer,
  type DiagnosticLog,
  type DiagnosticResult,
} from '@althar/worker-protocol'
import type { AgentRunLedger } from '@althar/worker-protocol/agent-runs'
import {
  DIAGNOSTIC_LEASE_MS,
  DIAGNOSTIC_RENEWAL_MS,
  MAX_DIAGNOSTIC_LOG_CHUNK,
  MAX_DIAGNOSTIC_OUTPUT,
  MAX_PROJECT_LOG_BYTES,
} from '@althar/worker-protocol/grpc'

import { fileErrorCode, privateDirectory, writePrivate } from '../../kit/files/privateFiles'
import { WorkerWorkspaceError } from './errors'
import { madeIn, moving, workerAttemptLifecycle, type WorkerAttemptState, workerRunLifecycle, type WorkerRunState } from './ledgerStates'

const id = (prefix: string) => `${prefix}_${randomUUID().replaceAll('-', '')}`
/**
 * The row a write returns, once the write has committed. `get` steps it once and commits it as the statement resets,
 * where node:sqlite drops the error of a ledger another connection holds and SQLite takes the write back: it would
 * return the row of a write that never happened. `all` runs it to its end, so a busy ledger throws, as `run` does.
 */
const written = (statement: StatementSync, ...values: SQLInputValue[]) => statement.all(...values)[0]
const invalid = (message: string) => new WorkerWorkspaceError('InvalidConfig', message)

// The ledger's file has no migrations: its tables and columns keep their first names (worker_home, home_id, a run's workspace_id).
const schema = `
  CREATE TABLE worker_home (key INTEGER PRIMARY KEY CHECK(key = 1), home_id TEXT NOT NULL) STRICT;
  CREATE TABLE worker_enrollment (
    id TEXT PRIMARY KEY,
    fingerprint TEXT NOT NULL UNIQUE,
    revoked INTEGER NOT NULL DEFAULT 0 CHECK(revoked IN (0, 1))
  ) STRICT;
  CREATE TABLE diagnostic (
    id TEXT PRIMARY KEY,
    worker_id TEXT NOT NULL REFERENCES worker_enrollment(id),
    fence TEXT NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('queued', 'offered', 'claimed', 'succeeded', 'failed', 'unknown')),
    lease_until INTEGER,
    output BLOB CHECK(output IS NULL OR length(output) <= ${MAX_DIAGNOSTIC_OUTPUT})
  ) STRICT;
  CREATE UNIQUE INDEX diagnostic_active ON diagnostic(worker_id) WHERE state IN ('queued', 'offered', 'claimed');
  PRAGMA user_version = 1;
`

type Active = { id: string; fence: string; state: 'queued' | 'offered' | 'claimed'; lease_until: number | null }
/** A worker the workspace enrolled and hasn't revoked, and the projects it may work on. */
export interface EnrolledWorker {
  readonly workerId: string
  readonly projectIds: ReadonlyArray<string>
  /** As the person added it: the name of the computer, or its SSH address; none for one enrolled by command. */
  readonly name?: string
  /** The SSH address it was set up at, where it was: a window signs its agents in there. */
  readonly ssh?: string
  /**
   * When it was last connected, as the workspace's clock had it: since `connectedAt`, and until `leftAt` where it has left
   * since. Null for one that has never connected; none where the workspace can't say, as for one enrolled before it kept this.
   */
  readonly seen?: { readonly connectedAt: number; readonly leftAt?: number } | null
}
type Project = { projectId: string; commandName: string }
const projectAttempt = (attemptId: string) => validWorkerProtocolId(attemptId, 'wpr_')

export const openWorkerStore = async (profile: string, workspaceId: string, now: () => number) => {
  if (!validWorkerProtocolId(workspaceId, 'home_')) throw invalid('The worker store needs an initialized workspace')
  const folder = await privateDirectory(join(profile, 'workers'), true)
  const path = join(folder, 'ledger.sqlite')
  const inspect = async () => {
    const stat = await lstat(path)
    if (
      !stat.isFile() ||
      stat.nlink !== 1 ||
      (process.platform !== 'win32' && (stat.mode & 0o077) !== 0) ||
      (process.getuid !== undefined && stat.uid !== process.getuid())
    )
      throw new WorkerWorkspaceError('UnsafePermissions', 'The worker ledger must be a private file owned by the workspace user')
  }
  try {
    await inspect()
  } catch (error) {
    if (fileErrorCode(error) !== 'ENOENT') throw error
    await writePrivate(path, '', false)
    await inspect()
  }
  const db = new DatabaseSync(path)
  try {
    // Leave contention to the caller's retry. A worker must never block the workspace event loop on another writer.
    db.exec('PRAGMA foreign_keys = ON; PRAGMA synchronous = EXTRA;')
    if (db.prepare('PRAGMA user_version').get()?.user_version === 0) {
      db.exec('BEGIN IMMEDIATE')
      if (db.prepare('PRAGMA user_version').get()?.user_version === 0) {
        db.exec(schema)
        db.prepare('INSERT INTO worker_home VALUES (1, ?)').run(workspaceId)
      }
      db.exec('COMMIT')
    }
    if (
      db.prepare('PRAGMA user_version').get()?.user_version !== 1 ||
      db.prepare('SELECT home_id FROM worker_home WHERE key = 1').get()?.home_id !== workspaceId
    ) {
      throw invalid('The worker ledger belongs to another workspace or uses an unsupported format')
    }

    // This table is additive. Older workspaces can still read and reconcile their
    // existing attempt records without interpreting the live log data.
    db.exec(`
      CREATE TABLE IF NOT EXISTS diagnostic_log (
        attempt_id TEXT PRIMARY KEY REFERENCES diagnostic(id),
        output BLOB NOT NULL CHECK(length(output) <= ${MAX_DIAGNOSTIC_OUTPUT})
      ) STRICT;
    `)
    db.exec(`
      CREATE TABLE IF NOT EXISTS project_attempt (
        id TEXT PRIMARY KEY,
        worker_id TEXT NOT NULL REFERENCES worker_enrollment(id),
        fence TEXT NOT NULL,
        project_id TEXT NOT NULL,
        command_name TEXT NOT NULL,
        state TEXT NOT NULL CHECK(state IN ('queued', 'offered', 'claimed', 'succeeded', 'failed', 'unknown', 'cancelled')),
        lease_until INTEGER,
        cancel_requested INTEGER NOT NULL DEFAULT 0 CHECK(cancel_requested IN (0, 1)),
        output BLOB CHECK(output IS NULL OR length(output) <= ${MAX_DIAGNOSTIC_OUTPUT})
      ) STRICT;
      CREATE UNIQUE INDEX IF NOT EXISTS project_active ON project_attempt(worker_id) WHERE state IN ('queued', 'offered', 'claimed');
      CREATE TABLE IF NOT EXISTS project_log (
        attempt_id TEXT PRIMARY KEY REFERENCES project_attempt(id),
        output BLOB NOT NULL CHECK(length(output) <= ${MAX_PROJECT_LOG_BYTES})
      ) STRICT;
      CREATE TABLE IF NOT EXISTS agent_worker_journal (
        worker_id TEXT PRIMARY KEY REFERENCES worker_enrollment(id),
        journal_id TEXT NOT NULL UNIQUE
      ) STRICT;
      CREATE TABLE IF NOT EXISTS agent_worker_project (
        worker_id TEXT NOT NULL REFERENCES worker_enrollment(id),
        project_id TEXT NOT NULL,
        PRIMARY KEY (worker_id, project_id)
      ) STRICT;
      CREATE TABLE IF NOT EXISTS agent_worker_run (
        id TEXT PRIMARY KEY,
        worker_id TEXT NOT NULL REFERENCES agent_worker_journal(worker_id),
        project_id TEXT NOT NULL,
        workspace_id TEXT NOT NULL,
        provider_id TEXT NOT NULL,
        state TEXT NOT NULL CHECK(state IN ('active', 'exited', 'stopped', 'start_failed')),
        exit_code INTEGER CHECK(exit_code IS NULL OR exit_code BETWEEN 0 AND 255)
      ) STRICT;
      CREATE UNIQUE INDEX IF NOT EXISTS agent_workspace_active ON agent_worker_run(workspace_id) WHERE state = 'active';
      CREATE INDEX IF NOT EXISTS agent_worker_previous ON agent_worker_run(worker_id, workspace_id) WHERE state IN ('exited', 'stopped');
      CREATE INDEX IF NOT EXISTS agent_worker_running ON agent_worker_run(worker_id) WHERE state = 'active';
      CREATE TABLE IF NOT EXISTS agent_worker_withdrawn (
        run_id TEXT PRIMARY KEY REFERENCES agent_worker_run(id)
      ) STRICT;
      CREATE TABLE IF NOT EXISTS agent_worker_folder (
        run_id TEXT PRIMARY KEY REFERENCES agent_worker_run(id),
        record TEXT NOT NULL CHECK(length(record) <= 65536),
        lost INTEGER NOT NULL DEFAULT 0 CHECK(lost IN (0, 1))
      ) STRICT;
      CREATE TABLE IF NOT EXISTS worker_profile (
        worker_id TEXT PRIMARY KEY REFERENCES worker_enrollment(id),
        name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 80),
        ssh TEXT CHECK(ssh IS NULL OR length(ssh) BETWEEN 1 AND 255),
        enrolled_at INTEGER NOT NULL
      ) STRICT;
      CREATE TABLE IF NOT EXISTS worker_seen (
        worker_id TEXT PRIMARY KEY REFERENCES worker_enrollment(id),
        connected_at INTEGER NOT NULL,
        left_at INTEGER
      ) STRICT;
      CREATE TABLE IF NOT EXISTS worker_seen_since (key INTEGER PRIMARY KEY CHECK(key = 1), at INTEGER NOT NULL) STRICT;
    `)
    // Since when it keeps them: a worker enrolled before then and not seen since may have connected all the same.
    db.prepare('INSERT OR IGNORE INTO worker_seen_since VALUES (1, ?)').run(now())
    const attempts = (table: 'diagnostic' | 'project_attempt', logs: 'diagnostic_log' | 'project_log') => {
      const appendLog = db.prepare(`
        INSERT INTO ${logs} (attempt_id, output)
        SELECT d.id, ? FROM ${table} d JOIN worker_enrollment w ON w.id = d.worker_id
        WHERE d.id = ? AND d.worker_id = ? AND d.fence = ? AND d.state = 'claimed' AND d.lease_until > ? AND w.revoked = 0
          AND coalesce((SELECT length(output) FROM ${logs} WHERE attempt_id = d.id), 0) = ?
        ON CONFLICT(attempt_id) DO UPDATE SET output = CAST(${logs}.output || excluded.output AS BLOB)
      `)
      const readLog = db.prepare(`SELECT d.state, l.output FROM ${table} d LEFT JOIN ${logs} l ON l.attempt_id = d.id WHERE d.id = ?`)

      const active = db.prepare(
        `SELECT id, fence, state, lease_until FROM ${table} WHERE worker_id = ? AND state IN ('queued', 'offered', 'claimed')`,
      )
      const offer = moving(db, workerAttemptLifecycle, table, {
        from: ['queued'],
        to: 'offered',
        set: 'lease_until = ?',
        where: 'worker_id = ?',
        returning: 'id, fence, state, lease_until',
        by: 'next',
      })
      const claim = moving(db, workerAttemptLifecycle, table, {
        from: ['offered'],
        to: 'claimed',
        set: 'lease_until = min(lease_until, ?)',
        where:
          'id = ? AND worker_id = ? AND fence = ? AND lease_until > ? AND EXISTS (SELECT 1 FROM worker_enrollment WHERE id = ? AND revoked = 0)',
        returning: 'lease_until',
        by: 'claim',
      })
      const renew = db.prepare(
        `UPDATE ${table} SET lease_until = ? WHERE id = ? AND worker_id = ? AND fence = ? AND state = 'claimed' AND lease_until > ? ${table === 'project_attempt' ? 'AND cancel_requested = 0' : ''} AND EXISTS (SELECT 1 FROM worker_enrollment WHERE id = ? AND revoked = 0) RETURNING lease_until`,
      )
      // How it ended, as its worker says: from its claim, or, said unknown, as it was offered.
      const complete = new Map(
        (['succeeded', 'failed', 'cancelled', 'unknown'] as const).map((to) => [
          to,
          moving(db, workerAttemptLifecycle, table, {
            from: to === 'unknown' ? ['claimed', 'offered'] : ['claimed'],
            to,
            set: 'output = ?',
            where: 'id = ? AND worker_id = ? AND fence = ? AND EXISTS (SELECT 1 FROM worker_enrollment WHERE id = ? AND revoked = 0)',
            by: 'complete',
          }),
        ]),
      )
      const result = db.prepare(`SELECT id, worker_id, state, output FROM ${table} WHERE id = ?`)
      const revoke = moving(db, workerAttemptLifecycle, table, {
        from: ['queued', 'offered', 'claimed'],
        to: 'unknown',
        where: 'worker_id = ?',
        by: 'revoke',
      })
      return { active, offer, claim, renew, complete, result, revoke, appendLog, readLog }
    }
    const diagnostic = attempts('diagnostic', 'diagnostic_log')
    const project = attempts('project_attempt', 'project_log')
    const forAttempt = (attemptId: string) => (projectAttempt(attemptId) ? project : diagnostic)
    const enrolled = db.prepare('SELECT id FROM worker_enrollment WHERE fingerprint = ? AND revoked = 0')
    const removed = db.prepare('SELECT 1 FROM worker_enrollment WHERE fingerprint = ? AND revoked = 1')
    const enrolledById = db.prepare('SELECT id FROM worker_enrollment WHERE id = ? AND revoked = 0')
    const listed = db.prepare(`SELECT w.id AS workerId, p.project_id AS projectId, f.name AS name, f.ssh AS ssh,
        s.connected_at AS connectedAt, s.left_at AS leftAt,
        (s.worker_id IS NULL AND f.enrolled_at >= (SELECT at FROM worker_seen_since WHERE key = 1)) AS never
      FROM worker_enrollment w
      LEFT JOIN agent_worker_project p ON p.worker_id = w.id LEFT JOIN worker_profile f ON f.worker_id = w.id
      LEFT JOIN worker_seen s ON s.worker_id = w.id
      WHERE w.revoked = 0 ORDER BY w.rowid, p.project_id`)
    const connectedNow = db.prepare(`INSERT INTO worker_seen (worker_id, connected_at, left_at)
      SELECT id, ?, NULL FROM worker_enrollment WHERE id = ? AND revoked = 0
      ON CONFLICT(worker_id) DO UPDATE SET connected_at = excluded.connected_at, left_at = NULL`)
    const leftNow = db.prepare('UPDATE worker_seen SET left_at = ? WHERE worker_id = ? AND left_at IS NULL')
    const withdraw = db.prepare(`INSERT OR IGNORE INTO agent_worker_withdrawn SELECT id FROM agent_worker_run
      WHERE worker_id = ? AND project_id = ? AND state = 'active'`)
    // A worker runs tasks side by side: many runs at once, one in each folder. An older ledger held one at a time.
    db.exec('DROP INDEX IF EXISTS agent_worker_active')
    const projectDetails = db.prepare('SELECT project_id AS projectId, command_name AS commandName FROM project_attempt WHERE id = ?')
    const cancellable = db.prepare(
      "SELECT 1 FROM project_attempt WHERE worker_id = ? AND id = ? AND fence = ? AND state = 'claimed' AND cancel_requested = 1",
    )
    const availableWorker = `
      SELECT id FROM worker_enrollment WHERE id = ? AND revoked = 0
        AND NOT EXISTS (SELECT 1 FROM diagnostic WHERE worker_id = worker_enrollment.id AND state IN ('queued', 'offered', 'claimed'))
        AND NOT EXISTS (SELECT 1 FROM project_attempt WHERE worker_id = worker_enrollment.id AND state IN ('queued', 'offered', 'claimed'))
        AND NOT EXISTS (SELECT 1 FROM agent_worker_run WHERE worker_id = worker_enrollment.id AND state = 'active')
    `
    const queued = madeIn(workerAttemptLifecycle, 'queued', 'enqueue')
    const enqueueDiagnostic = db.prepare(`
      INSERT INTO diagnostic (worker_id, id, fence, state) SELECT id, ?, ?, ${queued} FROM (${availableWorker}) RETURNING id
    `)
    const enqueueProject = db.prepare(`
      INSERT INTO project_attempt (worker_id, id, fence, project_id, command_name, state)
      SELECT id, ?, ?, ?, ?, ${queued} FROM (${availableWorker}) RETURNING id
    `)
    // A person's cancel: one not claimed yet is cancelled at once; one claimed, its worker is asked to stop it.
    const cancelUnclaimed = moving(db, workerAttemptLifecycle, 'project_attempt', {
      from: ['queued', 'offered'],
      to: 'cancelled',
      where: 'id = ?',
      by: 'cancel',
    })
    const askCancel = db.prepare("UPDATE project_attempt SET cancel_requested = 1 WHERE id = ? AND state = 'claimed'")
    const cancelled = db.prepare('SELECT state, cancel_requested FROM project_attempt WHERE id = ?')
    const journal = db.prepare(`
      INSERT INTO agent_worker_journal (worker_id, journal_id)
      SELECT id, ? FROM worker_enrollment WHERE id = ? AND revoked = 0
      ON CONFLICT(worker_id) DO UPDATE SET journal_id = excluded.journal_id
      WHERE agent_worker_journal.journal_id = excluded.journal_id
      RETURNING worker_id
    `)
    const previous = db.prepare(`
      SELECT 1 FROM agent_worker_run WHERE worker_id = ? AND workspace_id = ? AND state IN ('exited', 'stopped') LIMIT 1
    `)
    const runningAgent = db.prepare(`
      SELECT id AS runId, project_id AS projectId, provider_id AS providerId, workspace_id AS folderId
      FROM agent_worker_run WHERE worker_id = ? AND state = 'active' ORDER BY rowid
    `)
    // A run beside the worker's others: only a diagnostic or project command holds a worker to itself.
    const agentWorker = `
      SELECT id FROM worker_enrollment WHERE id = ? AND revoked = 0
        AND NOT EXISTS (SELECT 1 FROM diagnostic WHERE worker_id = worker_enrollment.id AND state IN ('queued', 'offered', 'claimed'))
        AND NOT EXISTS (SELECT 1 FROM project_attempt WHERE worker_id = worker_enrollment.id AND state IN ('queued', 'offered', 'claimed'))
    `
    const beginAgent = db.prepare(`
      INSERT INTO agent_worker_run (id, worker_id, project_id, provider_id, workspace_id, state)
      SELECT ?, candidate.id, ?, ?, ?, ${madeIn(workerRunLifecycle, 'active', 'begin')} FROM (${agentWorker}) candidate
      WHERE EXISTS (SELECT 1 FROM agent_worker_journal WHERE worker_id = candidate.id)
        AND EXISTS (SELECT 1 FROM agent_worker_project WHERE worker_id = candidate.id AND project_id = ?)
        AND NOT EXISTS (SELECT 1 FROM agent_worker_run WHERE workspace_id = ? AND state = 'active')
      RETURNING id
    `)
    const finishAgent = new Map(
      (['exited', 'stopped', 'start_failed'] as const).map((to) => [
        to,
        moving(db, workerRunLifecycle, 'agent_worker_run', {
          from: ['active'],
          to,
          set: 'exit_code = ?',
          where: 'id = ? AND worker_id = ?',
          by: 'finish',
        }),
      ]),
    )
    const keepFolder = db.prepare(`
      INSERT INTO agent_worker_folder (run_id, record) SELECT id, ? FROM agent_worker_run WHERE id = ? AND state = 'active'
      ON CONFLICT(run_id) DO UPDATE SET record = excluded.record
    `)
    // A ledger an earlier build of this release made has no `lost` yet.
    if (!(db.prepare('PRAGMA table_info(agent_worker_folder)').all() as Array<{ name: string }>).some(({ name }) => name === 'lost'))
      db.exec('ALTER TABLE agent_worker_folder ADD COLUMN lost INTEGER NOT NULL DEFAULT 0 CHECK(lost IN (0, 1))')
    const dropFolder = db.prepare('DELETE FROM agent_worker_folder WHERE run_id = ?')
    const endFolder = db.prepare('DELETE FROM agent_worker_folder WHERE run_id = ? AND lost = 0')
    const loseFolder = db.prepare('UPDATE agent_worker_folder SET lost = 1 WHERE run_id = ?')
    const lostFolders = db.prepare(`SELECT f.run_id AS runId, r.worker_id AS workerId, f.record FROM agent_worker_folder f
      JOIN agent_worker_run r ON r.id = f.run_id WHERE f.lost = 1`)
    const folderOf = db.prepare(`SELECT f.record FROM agent_worker_folder f JOIN agent_worker_run r ON r.id = f.run_id
      WHERE f.run_id = ? AND r.worker_id = ? AND r.state = 'active'`)
    const permits = db.prepare(`SELECT 1 FROM agent_worker_project p JOIN worker_enrollment w ON p.worker_id = w.id
      WHERE p.worker_id = ? AND p.project_id = ? AND w.revoked = 0`)
    const permitsRun = db.prepare(`SELECT 1 FROM agent_worker_run r
      JOIN agent_worker_project p ON p.worker_id = r.worker_id AND p.project_id = r.project_id
      JOIN worker_enrollment w ON w.id = r.worker_id
      WHERE r.worker_id = ? AND r.id = ? AND r.state = 'active' AND w.revoked = 0
        AND NOT EXISTS (SELECT 1 FROM agent_worker_withdrawn WHERE run_id = r.id)`)
    const agents: AgentRunLedger = {
      ranHere: (workerId, folderId) => previous.get(workerId, folderId) !== undefined,
      bind: (workerId, journalId) => written(journal, journalId, workerId) !== undefined,
      permits: (workerId, projectId) => permits.get(workerId, projectId) !== undefined,
      permitsRun: (workerId, runId) => permitsRun.get(workerId, runId) !== undefined,
      outstanding: (workerId) => runningAgent.all(workerId) as unknown as ReturnType<AgentRunLedger['outstanding']>,
      begin: (workerId, { runId, projectId, providerId, folderId }) =>
        written(beginAgent, runId, projectId, providerId, folderId, workerId, projectId, folderId) !== undefined,
      finish: (workerId, result) => {
        const state: WorkerRunState | undefined =
          result.outcome === AgentRunOutcome.EXITED
            ? 'exited'
            : result.outcome === AgentRunOutcome.STOPPED
              ? 'stopped'
              : result.outcome === AgentRunOutcome.START_FAILED
                ? 'start_failed'
                : undefined
        const finish = state === undefined ? undefined : finishAgent.get(state)
        if (finish === undefined) return false
        // Both or neither: a busy ledger leaves the run as it was, for its frame to be taken again.
        db.exec('BEGIN IMMEDIATE')
        try {
          const finished = finish.run(result.exitCode ?? null, result.runId, workerId).changes === 1
          // One its worker stopped keeping is kept, to say the workspace's copy is behind until its task opens there again.
          if (finished) endFolder.run(result.runId)
          db.exec('COMMIT')
          return finished
        } catch (error) {
          db.exec('ROLLBACK')
          throw error
        }
      },
    }
    /**
     * What the workspace keeps of a task's folder open on a worker, by the run that holds it there: what it needs to take the
     * folder up again after a restart, as the worker kept it (`AgentKeptRuns`). Kept while the run is outstanding.
     */
    const folders = {
      keep: (runId: string, record: string) => keepFolder.run(record, runId).changes === 1,
      drop: (runId: string) => void dropFolder.run(runId),
      of: (workerId: string, runId: string) => folderOf.get(runId, workerId)?.record as string | undefined,
      lose: (runId: string) => void loseFolder.run(runId),
      lost: () => lostFolders.all() as unknown as ReadonlyArray<{ runId: string; workerId: string; record: string }>,
      forget: (runId: string) => void dropFolder.run(runId),
    }
    return {
      agents,
      folders,
      close: () => db.close(),
      workerForCertificate: (fingerprint: string) => enrolled.get(fingerprint)?.id as string | undefined,
      /** The person removed the worker of this fingerprint, and hasn't added it again: it is told so when it connects. */
      workerRemoved: (fingerprint: string) => removed.get(fingerprint) !== undefined,
      /** Every worker enrolled and not revoked, in the order it was enrolled, with the projects it may work on. */
      workers(): ReadonlyArray<EnrolledWorker> {
        type Row = {
          workerId: string
          projectId: string | null
          name: string | null
          ssh: string | null
          connectedAt: number | null
          leftAt: number | null
          never: number | null
        }
        const byId = new Map<string, { projectIds: string[]; name: string | null; ssh: string | null; seen: EnrolledWorker['seen'] }>()
        for (const row of listed.all() as Row[]) {
          const seen =
            row.connectedAt !== null
              ? { connectedAt: row.connectedAt, ...(row.leftAt === null ? {} : { leftAt: row.leftAt }) }
              : row.never === 1
                ? null
                : undefined
          const worker = byId.get(row.workerId) ?? { projectIds: [], name: row.name, ssh: row.ssh, seen }
          if (row.projectId !== null) worker.projectIds.push(row.projectId)
          byId.set(row.workerId, worker)
        }
        return [...byId].map(([workerId, { projectIds, name, ssh, seen }]) => ({
          workerId,
          projectIds,
          ...(name === null ? {} : { name }),
          ...(ssh === null ? {} : { ssh }),
          ...(seen === undefined ? {} : { seen }),
        }))
      },
      /**
       * A worker's stream opened or closed: when it was last connected, kept so the window can tell one that never
       * reached this workspace from one that went offline, and since when.
       */
      seen(workerId: string, outcome: 'connected' | 'disconnected') {
        if (outcome === 'connected') connectedNow.run(now(), workerId)
        else leftNow.run(now(), workerId)
      },
      /**
       * Enrolls a worker by its certificate, as the workspace signed it for the person adding it: named as they know it, with the
       * SSH address it was set up at, where it was. Again with the same certificate, the same worker, renamed.
       */
      enrollNamed(fingerprint: string, name: string, ssh: string | null) {
        db.exec('BEGIN IMMEDIATE')
        try {
          // Removed before, and added again by the person: a new worker for the same key. The removed one keeps its
          // history under a fingerprint no key matches, so it stays out.
          db.prepare(
            `UPDATE worker_enrollment SET fingerprint = 'removed:' || id || ':' || fingerprint WHERE fingerprint = ? AND revoked = 1`,
          ).run(fingerprint)
          db.prepare('INSERT INTO worker_enrollment (id, fingerprint) VALUES (?, ?) ON CONFLICT(fingerprint) DO NOTHING').run(
            id('wrk'),
            fingerprint,
          )
          const workerId = enrolled.get(fingerprint)?.id
          if (typeof workerId !== 'string') throw invalid('This worker was removed. Add it again to make it a new key')
          db.prepare(`INSERT INTO worker_profile (worker_id, name, ssh, enrolled_at) VALUES (?, ?, ?, ?)
            ON CONFLICT(worker_id) DO UPDATE SET name = excluded.name, ssh = coalesce(excluded.ssh, worker_profile.ssh)`).run(
            workerId,
            name.slice(0, 80) || 'Worker',
            ssh,
            now(),
          )
          db.exec('COMMIT')
          return workerId
        } catch (error) {
          db.exec('ROLLBACK')
          throw error
        }
      },
      /** The projects a worker may work on, as the person picked them: those it loses stop their runs there, as `unassign` does. */
      assign(workerId: string, projectIds: ReadonlyArray<string>) {
        if (projectIds.some((projectId) => !validWorkerProtocolId(projectId, 'proj_'))) throw invalid('Choose projects of this workspace')
        db.exec('BEGIN IMMEDIATE')
        try {
          if (enrolledById.get(workerId) === undefined) throw invalid('No worker has that identity')
          const had = (
            db.prepare('SELECT project_id FROM agent_worker_project WHERE worker_id = ?').all(workerId) as Array<{
              project_id: string
            }>
          ).map((row) => row.project_id)
          for (const gone of had.filter((projectId) => !projectIds.includes(projectId))) {
            withdraw.run(workerId, gone)
            db.prepare('DELETE FROM agent_worker_project WHERE worker_id = ? AND project_id = ?').run(workerId, gone)
          }
          for (const projectId of projectIds)
            db.prepare('INSERT INTO agent_worker_project (worker_id, project_id) VALUES (?, ?) ON CONFLICT DO NOTHING').run(
              workerId,
              projectId,
            )
          db.exec('COMMIT')
        } catch (error) {
          db.exec('ROLLBACK')
          throw error
        }
      },
      enroll(fingerprint: string, projectId?: string) {
        db.exec('BEGIN IMMEDIATE')
        try {
          db.prepare('INSERT INTO worker_enrollment (id, fingerprint) VALUES (?, ?) ON CONFLICT(fingerprint) DO NOTHING').run(
            id('wrk'),
            fingerprint,
          )
          const workerId = enrolled.get(fingerprint)?.id
          if (typeof workerId !== 'string') throw invalid('This certificate was revoked. Enroll a replacement certificate')
          if (projectId !== undefined)
            db.prepare('INSERT INTO agent_worker_project (worker_id, project_id) VALUES (?, ?) ON CONFLICT DO NOTHING').run(
              workerId,
              projectId,
            )
          db.exec('COMMIT')
          return workerId
        } catch (error) {
          db.exec('ROLLBACK')
          throw error
        }
      },
      unassign(workerId: string, projectId: string) {
        db.exec('BEGIN IMMEDIATE')
        try {
          withdraw.run(workerId, projectId)
          db.prepare('DELETE FROM agent_worker_project WHERE worker_id = ? AND project_id = ?').run(workerId, projectId)
          db.exec('COMMIT')
        } catch (error) {
          db.exec('ROLLBACK')
          throw error
        }
      },
      revoke(workerId: string) {
        db.exec('BEGIN IMMEDIATE')
        try {
          const revoked = db.prepare('UPDATE worker_enrollment SET revoked = 1 WHERE id = ?').run(workerId)
          if (revoked.changes !== 1) throw invalid('No worker has that identity')
          diagnostic.revoke.run(workerId)
          project.revoke.run(workerId)
          db.exec('COMMIT')
        } catch (error) {
          db.exec('ROLLBACK')
          throw error
        }
      },
      enqueue(workerId: string, command?: Project) {
        const attemptId = id(command === undefined ? 'watt' : 'wpr')
        const fence = id('wfn')
        const row =
          command === undefined
            ? written(enqueueDiagnostic, attemptId, fence, workerId)
            : written(enqueueProject, attemptId, fence, command.projectId, command.commandName, workerId)
        if (row === undefined) throw invalid('Choose an enrolled worker with no outstanding attempt')
        return attemptId
      },
      cancel(attemptId: string) {
        // Both or neither, and read as they leave it.
        db.exec('BEGIN IMMEDIATE')
        let row: Record<string, SQLOutputValue> | undefined
        try {
          cancelUnclaimed.run(attemptId)
          askCancel.run(attemptId)
          row = cancelled.get(attemptId)
          db.exec('COMMIT')
        } catch (error) {
          db.exec('ROLLBACK')
          throw error
        }
        if (row === undefined || typeof row.state !== 'string') throw invalid('No project run has that attempt identity')
        return { attemptId, state: row.state, cancellationRequested: row.cancel_requested === 1 }
      },
      cancellationRequested(workerId: string, attemptId: string, fence: string) {
        return cancellable.get(workerId, attemptId, fence) !== undefined
      },
      result(attemptId: string) {
        const row = forAttempt(attemptId).result.get(attemptId) as
          | { id: string; worker_id: string; state: string; output: Uint8Array | null }
          | undefined
        if (row === undefined) throw invalid('No worker run has that attempt identity')
        return {
          attemptId: row.id,
          workerId: row.worker_id,
          state: row.state,
          output: row.output === null ? null : Buffer.from(row.output).toString('utf8'),
        }
      },
      next(workerId: string, supportsProjectCommands = false): Omit<DiagnosticOffer, '$typeName'> | undefined {
        const at = now()
        const next = (store: typeof diagnostic) =>
          (written(store.offer, at + DIAGNOSTIC_LEASE_MS, workerId) ?? store.active.get(workerId)) as Active | undefined
        const row = next(diagnostic) ?? (supportsProjectCommands ? next(project) : undefined)
        if (row === undefined) return
        return {
          attemptId: row.id,
          ...(projectAttempt(row.id)
            ? {
                projectCommand: { $typeName: 'althar.worker.v1.ProjectCommand', ...(projectDetails.get(row.id) as Project) },
              }
            : {}),
          fence: row.fence,
          claimableForMs: row.state === 'offered' ? Math.max(0, Math.min(DIAGNOSTIC_LEASE_MS, (row.lease_until ?? at) - at)) : 0,
        }
      },
      claim(workerId: string, attemptId: string, fence: string, maximumMs = DIAGNOSTIC_LEASE_MS) {
        const at = now()
        const row = written(forAttempt(attemptId).claim, at + maximumMs, attemptId, workerId, fence, at, workerId)
        return row === undefined ? 0 : Math.max(0, Math.min(DIAGNOSTIC_LEASE_MS, Number(row.lease_until) - now()))
      },
      renew(workerId: string, attemptId: string, fence: string, maximumMs: number) {
        const at = now()
        const row = written(
          forAttempt(attemptId).renew,
          at + Math.min(DIAGNOSTIC_RENEWAL_MS, maximumMs),
          attemptId,
          workerId,
          fence,
          at,
          workerId,
        )
        return row === undefined ? 0 : Math.max(0, Math.min(DIAGNOSTIC_RENEWAL_MS, Number(row.lease_until) - now()))
      },
      appendLog(workerId: string, chunk: DiagnosticLog) {
        if (
          !Number.isSafeInteger(chunk.offset) ||
          chunk.offset < 0 ||
          chunk.output.length === 0 ||
          chunk.output.length > MAX_DIAGNOSTIC_LOG_CHUNK ||
          chunk.offset + chunk.output.length > (projectAttempt(chunk.attemptId) ? MAX_PROJECT_LOG_BYTES : MAX_DIAGNOSTIC_OUTPUT)
        )
          return false
        return (
          forAttempt(chunk.attemptId).appendLog.run(chunk.output, chunk.attemptId, workerId, chunk.fence, now(), chunk.offset).changes === 1
        )
      },
      log(attemptId: string, offset: number) {
        const row = forAttempt(attemptId).readLog.get(attemptId) as { state: string; output: Uint8Array | null } | undefined
        if (row === undefined) throw invalid('No worker run has that attempt identity')
        const bytes = Buffer.from(row.output ?? [])
        if (!Number.isSafeInteger(offset) || offset < 0 || offset > bytes.length)
          throw invalid('The log offset is outside the received output')
        return { attemptId, state: row.state, offset, nextOffset: bytes.length, bytesBase64: bytes.subarray(offset).toString('base64') }
      },
      complete(workerId: string, result: DiagnosticResult) {
        const state: WorkerAttemptState =
          result.outcome === DiagnosticOutcome.CANCELLED
            ? 'cancelled'
            : result.outcome === DiagnosticOutcome.UNKNOWN
              ? 'unknown'
              : result.outcome === DiagnosticOutcome.SUCCEEDED
                ? 'succeeded'
                : 'failed'
        if (state === 'cancelled' && !cancellable.get(workerId, result.attemptId, result.fence)) return false
        const complete = forAttempt(result.attemptId).complete.get(state)
        return complete?.run(result.output, result.attemptId, workerId, result.fence, workerId).changes === 1
      },
    }
  } catch (error) {
    db.close()
    throw error
  }
}

/** Whether another connection held the ledger: the operator's call retries, and the live listener takes its frame again. */
export const ledgerBusy = (error: unknown): boolean =>
  fileErrorCode(error) === 'ERR_SQLITE_ERROR' &&
  typeof error === 'object' &&
  error !== null &&
  'errcode' in error &&
  typeof error.errcode === 'number' &&
  (error.errcode & 0xff) === 5 // SQLite's primary SQLITE_BUSY code.

const operatorCall = <A>(run: () => Promise<A>) =>
  Effect.tryPromise({ try: run, catch: (error) => error }).pipe(
    Effect.retry({ times: 40, schedule: Schedule.spaced('25 millis'), while: ledgerBusy }),
    Effect.mapError((error) =>
      ledgerBusy(error) ? new WorkerWorkspaceError('StorageUnavailable', 'The worker ledger is busy. Try the command again.') : error,
    ),
  )

/** The operator's process can retry a ledger statement without blocking the live worker listener. */
export const withWorkerStore = <A>(
  profile: string,
  workspaceId: string,
  operation: (store: Awaited<ReturnType<typeof openWorkerStore>>) => A | Promise<A>,
) =>
  Effect.scoped(
    Effect.gen(function* () {
      const clock = yield* Clock.Clock
      const store = yield* Effect.acquireRelease(
        operatorCall(() => openWorkerStore(profile, workspaceId, () => clock.currentTimeMillisUnsafe())),
        (ledger) => Effect.sync(() => ledger.close()),
      )
      return yield* operatorCall(async () => operation(store))
    }),
  )
