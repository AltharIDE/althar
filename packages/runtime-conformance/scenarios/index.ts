import type { Scenario } from '../src/index'
import { accounts } from './accounts'
import { commands } from './commands'
import { connections } from './connections'
import { keeps } from './keeps'
import { marks } from './marks'
import { models } from './models'
import { presets } from './presets'
import { projects } from './projects'
import { reads } from './reads'
import { rules } from './rules'
import { settings } from './settings'
import { tasks } from './tasks'

/** Every scenario the runtimes are held to each other by, by what it is of. */
export const scenarios: ReadonlyArray<Scenario> = [
  ...reads,
  ...settings,
  ...rules,
  ...projects,
  ...marks,
  ...keeps,
  ...presets,
  ...accounts,
  ...models,
  ...connections,
  ...commands,
  ...tasks,
]
