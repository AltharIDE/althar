import { words } from '@althar/words'
import type { ThreadItem } from '@althar/contracts'
import { asQuote } from '@althar/ui/composer'

import type { Client } from '../../data/client'

/*
 * A chat with no project made a task: what its project's coordinator is told, its title and every message the person sent
 * in it, read from its thread page by page, however long it is and whether the window had read it or not.
 */

/** How many items a page of the thread read for it holds: the most a read takes. */
const PAGE = 500

/** What the coordinator is told, making a task of a chat: its title, and what the person said in it, quoted. */
export const taskOfChat = (title: string, said: ReadonlyArray<string>) =>
  [words.app.projects.handOff.ask(title), ...said.map(asQuote)].join('\n\n')

/** What the person said among a thread's items, in order. */
export const saidAmong = (items: ReadonlyArray<ThreadItem>): ReadonlyArray<string> =>
  items.flatMap((item) => (item.kind === 'user_message' && item.content.text.trim() !== '' ? [item.content.text] : []))

/** What the person said in a chat's thread, every page of it, oldest first. */
export const saidInChat = async (client: Client, threadId: string): Promise<ReadonlyArray<string>> => {
  let page = await client.getThread({ threadId, limit: PAGE })
  const pages = [page.items]
  for (let first = page.items[0]; page.earlier && first !== undefined; first = page.items[0]) {
    page = await client.getThread({ threadId, before: first.sequence, limit: PAGE })
    pages.unshift(page.items)
  }
  return saidAmong(pages.flat())
}
