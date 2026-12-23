/* @althar/ui/thread: the conversation, in a file for each part of it. */

import { asks } from './asks'
import { canvas } from './canvas'
import { code } from './code'
import { conversation } from './conversation'
import { plan } from './plan'
import { reviews } from './reviews'

export const thread = { ...asks, ...canvas, ...code, ...conversation, ...plan, ...reviews }
