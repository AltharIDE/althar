/* @althar/ui/setup: a project's settings and the first run's steps about it, in a file for each part of them. */

import { folders } from './folders'
import { preferences } from './preferences'
import { previews } from './previews'
import { repositories } from './repositories'
import { rules } from './rules'
import { running } from './running'

export const projectSetup = { ...rules, ...previews, ...preferences, ...folders, ...repositories, ...running }
