import type { Scenario } from '../src/index'
import { commands } from './commands'
import { keeps } from './keeps'
import { marks } from './marks'
import { presets } from './presets'
import { projects } from './projects'
import { reads } from './reads'
import { settings } from './settings'
import { tasks } from './tasks'

/** Every scenario the runtimes are held to each other by, by what it is of. */
export const scenarios: ReadonlyArray<Scenario> = [
  ...reads,
  ...settings,
  ...projects,
  ...marks,
  ...keeps,
  ...presets,
  ...commands,
  ...tasks,
]
