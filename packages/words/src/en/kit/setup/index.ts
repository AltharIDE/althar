/* @althar/ui/setup: Settings’ parts and the first run’s, in two files: this computer’s and a project’s. */

import { computerSetup } from './computer'
import { projectSetup } from './project'

export const setup = { ...computerSetup, ...projectSetup }
