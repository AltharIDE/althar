/* What several of the window’s screens say (shared/words, tasks, merges, window, repositories, data, main.tsx). */

import { data } from './data'
import { links } from './links'
import { merges } from './merges'
import { repositories } from './repositories'
import { tasks } from './tasks'
import { windowWords } from './window'
import { naming } from './words'

export const shared = { ...tasks, ...naming, ...merges, ...windowWords, ...repositories, ...data, ...links }
