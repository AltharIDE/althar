import { words } from '@althar/words'

import { GOAL_LENGTH } from '../messages/goals'
import type { CodeOf } from '../versions/errorCodes'

/*
 * What a client says of the codes about its workspace itself that need more than a sentence looked up by why
 * (errorWords.ts looks up the rest): a goal, a worker not removed and Althar Cloud. Each in the words the runtime said before codes.
 */

export const goalRefused = ({ why }: CodeOf<'GoalRefused'>): string | undefined => {
  const said = words.errors.workspace.goalRefused
  return why === 'length' ? said.length(GOAL_LENGTH) : said[why]
}

/** A worker not removed, by why: what keeps it, and where a task couldn't come back, which and what its move said. */
export const workerRemoveRefused = (code: CodeOf<'WorkerRemoveRefused'>): string | undefined => {
  const said = words.errors.workspace.workerRemoveRefused
  switch (code.why) {
    case 'working':
      return said.working(code.name, code.count)
    case 'stranded':
      return said.stranded(code.name)
    case 'kept':
      return said.kept(code.name, code.task, code.problem)
    case 'arriving':
      return said.arriving(code.name)
    case 'offline':
      return said.offline(code.name)
    case 'unknown':
      return undefined
  }
}

/** What Althar Cloud refused of the person's account, or couldn't be asked, by why. */
export const cloudRefused = ({ why, handle }: CodeOf<'CloudRefused'>): string | undefined => {
  const said = words.errors.workspace.cloudRefused
  return why === 'handle_taken' ? said.handle_taken(handle) : said[why]
}
