/* Home: the workspace you come back to, and a chat open on it. */

import { formats } from '../../../formats'

const { number, plural } = formats('en-GB')

/** Home: the window you come back to. */
interface HomeText {
  /** The page's name, for its outline. */
  title: string
  /** Over the calls that wait on you. */
  needs: string
  /** The line that opens what the loop did: how many things, since when you last looked (3 h ago). */
  since: (n: number, when: string) => string
  /** Where the way back from an open chat goes. */
  back: string
  /** The key that goes back, said in the way back's tooltip. */
  backKey: string
}

export const home: HomeText = {
  title: 'Home',
  needs: 'Needs you',
  since: (n, when) => `${plural(n, { one: '1 thing', other: `${number(n)} things` })} since you looked, ${when}`,
  back: 'Home',
  backKey: 'Esc',
}

/** ChatBar: the bar over a chat open on the home. */
interface ChatBarText {
  pin: string
  unpin: string
  /** The menu of the rest, and its button. */
  more: string
  rename: string
  /** Over the projects it can be made a task in. */
  makeTask: string
  archive: string
}

export const chatBar: ChatBarText = {
  pin: 'Pin',
  unpin: 'Unpin',
  more: 'Chat options',
  rename: 'Rename',
  makeTask: 'Make it a task in',
  archive: 'Archive',
}
