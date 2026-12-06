import { Ids, newId } from '@althar/domain'
import { Clock, Duration, Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { timestamp } from '../../store/records/records'

/** True the first time for this subject and `bucket`, recorded so a restart or another sweep doesn't repeat it. */
export const onceFor = (projectId: string, subjectType: string, subjectId: string, bucket: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [heard] = yield* sql`SELECT 1 FROM observations WHERE subject_type = ${subjectType}
      AND subject_id = ${subjectId} AND kind = ${bucket} LIMIT 1`
    if (heard !== undefined) return false
    yield* sql`INSERT INTO observations ${sql.insert({
      id: yield* newId(Ids.observation),
      projectId,
      subjectType,
      subjectId,
      kind: bucket,
      payload: '{}',
      source: 'althar',
      observedAt: yield* timestamp,
    })}`
    return true
  })

/** True the first time in each `every` for this subject. */
export const onceIn = (projectId: string, subjectType: string, subjectId: string, every: Duration.Duration) =>
  Effect.flatMap(Clock.currentTimeMillis, (now) =>
    onceFor(projectId, subjectType, subjectId, String(Math.floor(now / Duration.toMillis(every)))),
  )

/** True the first time in each hour for this subject. */
export const onceAnHour = (projectId: string, subjectType: string, subjectId: string) =>
  onceIn(projectId, subjectType, subjectId, Duration.hours(1))

/** Retry news hourly while a step is still waiting to be taken. */
export const recordErrandWake = (projectId: string, errandId: string, stepKey: string) =>
  onceAnHour(projectId, 'errand_wake', `${errandId}/${stepKey}`)
