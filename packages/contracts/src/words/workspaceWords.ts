import { words } from '@althar/words'

import { GOAL_LENGTH } from '../messages/goals'
import type { CodeOf } from '../versions/errorCodes'

/*
 * What a client says of the codes about its workspace itself that need more than a sentence looked up by why
 * (errorWords.ts looks up the rest): a goal and Althar Cloud. Each in the words the runtime said before codes.
 */

export const goalRefused = ({ why }: CodeOf<'GoalRefused'>): string | undefined => {
  const said = words.errors.workspace.goalRefused
  return why === 'length' ? said.length(GOAL_LENGTH) : said[why]
}

/** What Althar Cloud refused of the person's account, or couldn't be asked, by why. */
export const cloudRefused = ({ why, handle }: CodeOf<'CloudRefused'>): string | undefined => {
  const said = words.errors.workspace.cloudRefused
  return why === 'handle_taken' ? said.handle_taken(handle) : said[why]
}
