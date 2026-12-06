import { afterEach, beforeEach } from 'vite-plus/test'

import { begin } from '../budget/deadline'
import { fromRoot } from '../quarantine/flaky'
import { isolateGit } from './git'
import { held, lapsedOf } from '../quarantine/quarantine'
import { refusedList } from './refused'

/* A test's git never looks for a repository above the temporary folder, so it can't write into a task's (git.ts). */
isolateGit()

/*
 * A row's state moved along an edge its lifecycle doesn't draw fails the test that moves it, where a release says it in
 * its log and moves it all the same (the runtime's records.ts, `move`). The move is refused where it is made, and told
 * here too, so the test fails however the refusal was caught, on whatever fiber.
 */
process.env.ALTHAR_REFUSE_FORBIDDEN_MOVES = '1'
const refused = refusedList()

/* What this job read of the quarantine as it started (quarantine/quarantine.ts): none on a computer, or at night. */
const quarantine = held()

beforeEach((context) => {
  refused.length = 0
  /* Each test's waits give up a little before its own time does (budget/deadline.ts). */
  begin(context.task.timeout)
  /*
   * A test whose quarantine lapsed is skipped where quarantine is read: on pull requests, in the queue, after merge.
   * Where coverage is measured it runs, failing nothing, as a quarantined test does, so what it covers still counts.
   */
  if (process.env.QUARANTINE_LAPSED === 'run') return
  const issue = lapsedOf(quarantine, { file: fromRoot(context.task.file.filepath), name: context.task.fullTestName })
  if (issue !== undefined) context.skip(`its quarantine lapsed (#${issue}): it runs at night, where it gates`)
})

afterEach(() => {
  const moves = refused.splice(0)
  if (moves.length > 0) throw new Error(`Refused ${moves.length === 1 ? 'a move' : `${moves.length} moves`}: ${moves.join('; ')}`)
})
