import type { Person } from '../model/model'

/*
 * What every code host shares of who a comment speaks to and who made a
 * commit (`Hosting.mentions`, `CodeHost.madeBy`): a mention is `@` and a
 * handle, at the start of the words or after a space or punctuation, with
 * none of a handle's letters after it; what speaks to no one is left out,
 * code, fenced or inline, and lines quoted from someone else. Each host says
 * how a login is its handle, and how its bots sign a commit.
 */

/** A comment's words that speak: without its code, fenced or inline, and the lines it quotes. */
const spoken = (body: string) =>
  body
    .replace(/^[ \t]*(```|~~~)[^]*?^[ \t]*\1[^\n]*$/gm, '')
    .replace(/`[^`\n]*`/g, '')
    .split('\n')
    .filter((line) => !/^\s*>/.test(line))
    .join('\n')

/** Text as a pattern matches it, as it is. */
const literally = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')

/**
 * Whether words mention `handle`, in any case: `@handle`, at their start or after anything but a handle's letters, `@`,
 * `/` or a dot (an address, a path), and followed by none of a handle's letters, nor a dot before one (`@john` isn't in
 * `@john.smith`). A sentence's full stop after it is no letter of it.
 */
export const mentioned = (body: string, handle: string) =>
  handle.trim() !== '' && new RegExp(`(?<![\\w@/.\`-])@${literally(handle.trim())}(?![\\w-]|\\.[\\w-])`, 'iu').test(spoken(body))

/** Whether words mention `handle` quoted, as Bitbucket Data Center writes a name with spaces or dots: `@"jane.doe"`. */
export const mentionedQuoted = (body: string, handle: string) =>
  handle.trim() !== '' && spoken(body).toLowerCase().includes(`@"${handle.trim().toLowerCase()}"`)

/** A name a bot signs with on any host that has no other way to say so: `claude[bot]`. */
export const botName = (name: string) => /\[bot\]$/i.test(name.trim())

/**
 * A commit's author as git names them, where the host links them to no account: their address stands for the account,
 * their name for its login, and `bot` is the host's own reading of them.
 */
export const authorAsCommitted = (author: { readonly name: string; readonly email: string }, bot: boolean): Person => ({
  id: author.email === '' ? author.name : author.email,
  login: author.name,
  name: author.name,
  bot,
})

/** A git person as `Name <address>` gives them, as Bitbucket Cloud says a commit's author: the address empty where none is given. */
export const authorFrom = (raw: string) => {
  const said = /^(.*?)\s*<([^<>]*)>\s*$/.exec(raw.trim())
  return said === null ? { name: raw.trim(), email: '' } : { name: said[1] ?? '', email: said[2] ?? '' }
}
