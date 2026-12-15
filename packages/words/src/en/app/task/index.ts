/* A task’s screen (features/task, features/team). */

import { asks } from './calls'
import { made } from './outputs'
import { partsOfTask } from './parts'
import { thread } from './thread'
import { screens } from './view'

export const task = { ...screens, ...partsOfTask, ...made, ...asks, ...thread }
