import type { BoardSnapshot } from '@althar/contracts'

import { lanesOf as appLanesOf } from '../../../src/renderer/features/board/lanes'
import { CHAT_TASK } from '../data'
import { lab } from '../state'

export * from '../../../src/renderer/features/board/lanes'

/*
 * The board's lanes as the app makes them, but for the artifact's chat: an
 * aside on Scratch, the app keeps it off the lanes while it works, in Asides
 * at the head of Up next, so answering its question seems to make it vanish.
 * Here, while its chat works (drawing its first version, or on the person's
 * answer), it is in Running, where the board's story says it should be;
 * today's card leaves it where the app does.
 */
export const lanesOf = (board: BoardSnapshot, merging?: ReadonlySet<string>, queuing?: ReadonlySet<string>) => {
  const lanes = appLanesOf(board, merging, queuing)
  if (lab.get().card === 'today') return lanes
  const chat = lanes.scratch.find((one) => one.taskId === CHAT_TASK && one.phase === 'running')
  if (chat === undefined) return lanes
  return {
    ...lanes,
    scratch: lanes.scratch.filter((one) => one !== chat),
    running: [...lanes.running, chat],
    atWork: lanes.atWork + 1,
  }
}
