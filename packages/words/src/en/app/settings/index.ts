/* Settings (features/settings, projectSettings, rules, accounts, featureFlags, usage, updates, update). */

import { accounts } from './accounts'
import { agents } from './agents'
import { computers } from './computers'
import { general } from './general'
import { project } from './project'
import { rules } from './rules'
import { usage } from './usage'

export const settings = { ...general, ...agents, ...computers, ...project, ...rules, ...usage, ...accounts }
