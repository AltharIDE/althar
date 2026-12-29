import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { WAITING, waitingProfile } from './waitingProfile'

/*
 * The profile of what waits on the person (waitingProfile.ts) as a runtime that stopped in the middle leaves it: a folder
 * being made, a review being posted, an issue being filed and one waiting to be, and a review posted whose task is open
 * still. What starts on it next settles each before it answers.
 */

const NEXT_YEAR = '2027-11-30T09:00:00.000Z'

export const interruptedProfile = async (): Promise<string> => {
  const profile = await waitingProfile()
  const db = new DatabaseSync(join(profile, 'althar.sqlite'))
  const left = (table: 'review_drafts' | 'issue_drafts', draftId: string, state: string, more: Readonly<Record<string, string>> = {}) => {
    const set = Object.entries({ state, ...more })
    db.prepare(`UPDATE ${table} SET ${set.map(([column]) => `${column} = ?`).join(', ')}, error = NULL WHERE id = ?`).run(
      ...set.map(([, value]) => value),
      draftId,
    )
    db.prepare(`UPDATE thread_items SET content = json_set(content, '$.state', ?, '$.error', NULL) WHERE subject_id = ?`).run(
      state,
      draftId,
    )
  }
  db.exec('BEGIN')
  left('review_drafts', WAITING.review.pending, 'posting', { verdict: 'changes' })
  db.prepare(`UPDATE thread_items SET content = json_set(content, '$.verdict', 'changes') WHERE subject_id = ?`).run(WAITING.review.pending)
  left('issue_drafts', WAITING.issue.pending, 'filing')
  left('issue_drafts', WAITING.issue.failed, 'waiting', { waiting_until: NEXT_YEAR })
  const { changes } = db
    .prepare(
      `UPDATE folders SET state = 'preparing', base_commit = NULL WHERE id = (SELECT min(id) FROM folders WHERE kind IS NULL AND state = 'ready')`,
    )
    .run()
  if (changes !== 1) throw new Error('No folder of its tasks was being made')
  db.exec('COMMIT')
  db.close()
  return profile
}
