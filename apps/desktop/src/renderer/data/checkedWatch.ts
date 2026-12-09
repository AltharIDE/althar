import { ApiError, FeedPositions, type FeedPosition } from '@althar/contracts'
import { Schema } from 'effect'

const snapshotRequired = () =>
  new ApiError({ reason: 'SnapshotRequired', message: 'This home’s history changed. Read a fresh snapshot before continuing.' })

/** Whether a place can be one of a log's: none before its first change, and a change's checkpoint at every other. */
const placed = (position: FeedPosition) => (position.sequence === 0) === (position.checkpoint === null)

/** Why places a read says aren't the window's to watch from: another home's, or one that can't be a log's. */
const refusal = (positions: FeedPositions, homeId: string): ApiError | undefined =>
  positions.homeId !== homeId
    ? new ApiError({ reason: 'HomeMismatch', message: 'This snapshot belongs to another home.' })
    : positions.logs.every(placed)
      ? undefined
      : snapshotRequired()

/** Where a read says each of the home's logs stood, checked as the window opens: this home's, each a place a log can have. */
export const checkedPositions = (value: unknown, homeId: string): FeedPositions => {
  const positions = Schema.decodeUnknownSync(FeedPositions)(value)
  const refused = refusal(positions, homeId)
  if (refused !== undefined) throw refused
  return positions
}
