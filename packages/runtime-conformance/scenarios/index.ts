import type { Scenario } from '../src/index'
import { commands } from './commands'
import { marks } from './marks'
import { projects } from './projects'
import { reads } from './reads'
import { settings } from './settings'
import { tasks } from './tasks'

/** Every scenario the runtimes are held to each other by, by what it is of. */
export const scenarios: ReadonlyArray<Scenario> = [...reads, ...settings, ...projects, ...marks, ...commands, ...tasks]
