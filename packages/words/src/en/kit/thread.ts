/* @althar/ui/thread: the conversation. */

import { formats } from '../../formats'

const { number, plural } = formats('en-GB')

/** Stuck: a task that couldn't finish, asking what next. */
interface StuckText {
  kicker: string
  after: (step: string, tries: number) => string
  tried: string
  read: string
  tell: string
  tellPlaceholder: string
  send: string
  cancel: string
  empty: string
  retry: string
  /** The menu of models' name. */
  retryLabel: string
  /** The menu's last row, which opens every model. */
  all: string
  again: string
  abandon: string
  told: string
  retried: (agent: string) => string
  /** Beside what was answered, where there is something to add; none by default. */
  retriedNote?: string
  tryingAgain: string
  abandoned: string
  abandonedNote?: string
  undo: string
  report: string
}

const stuck: StuckText = {
  kicker: 'Stuck',
  after: (step, tries) => (tries === 0 ? step : `${step}, after ${plural(tries, { one: '1 try', other: `${number(tries)} tries` })}`),
  tried: 'What it tried',
  read: 'Why',
  tell: 'Tell the lead',
  tellPlaceholder: 'What should it do instead?',
  send: 'Send to the lead',
  cancel: 'Cancel',
  empty: 'Say what it should do first',
  retry: 'Continue with another model',
  retryLabel: 'Continue with',
  all: 'All models',
  again: 'Try again',
  abandon: 'Abandon this step',
  told: 'Told the lead',
  retried: (agent) => `Continuing with ${agent}`,
  tryingAgain: 'Trying again',
  abandoned: 'Abandoned',
  undo: 'Undo',
  report: 'Report this',
}

export const thread = { stuck }
