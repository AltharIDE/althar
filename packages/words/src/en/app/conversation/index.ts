/* What every screen with a conversation shares (shared/thread, conversation, composer, items, cards, calls, models, dictation, code, instructions). */

import { input } from './input'
import { thread } from './thread'

export const conversation = { ...thread, ...input }
