import { words } from '@althar/words'
import { ApiError, FeedPositions, type FeedPosition } from '@althar/contracts'
import { Schema } from 'effect'

const snapshotRequired = () => new ApiError({ reason: 'SnapshotRequired', message: words.app.shared.checkedWatch.historyChanged })

/** Whether a place can be one of a log's: none before its first change, and a change's checkpoint at every other. */
const placed = (position: FeedPosition) => (position.sequence === 0) === (position.checkpoint === null)

/** Why places a read says aren't the window's to watch from: another workspace's, or one that can't be a log's. */
const refusal = (positions: FeedPositions, workspaceId: string): ApiError | undefined =>
  positions.workspaceId !== workspaceId
    ? new ApiError({ reason: 'HomeMismatch', message: words.app.shared.checkedWatch.anotherWorkspace })
    : positions.logs.every(placed)
      ? undefined
      : snapshotRequired()

/** Where a read says each of the workspace's logs stood, checked as the window opens: this workspace's, each a place a log can have. */
export const checkedPositions = (value: unknown, workspaceId: string): FeedPositions => {
  const positions = Schema.decodeUnknownSync(FeedPositions)(value)
  const refused = refusal(positions, workspaceId)
  if (refused !== undefined) throw refused
  return positions
}
