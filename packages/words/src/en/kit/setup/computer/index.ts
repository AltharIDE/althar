/* @althar/ui/setup: this computer, its agents, accounts, connections and workers, in a part for each. */

import { accountWords } from './accounts'
import { agentWords } from './agents'
import { altharWords } from './althar'
import { computersWords } from './computers'
import { connectionWords } from './connections'
import { phoneWords } from './phones'
import { toolsWords } from './tools'
import { workerWords } from './workers'

export const computerSetup = {
  ...altharWords,
  ...accountWords,
  ...agentWords,
  ...computersWords,
  ...workerWords,
  ...phoneWords,
  ...connectionWords,
  ...toolsWords,
}
