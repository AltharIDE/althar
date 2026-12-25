import { words } from '@althar/words'

/*
 * What a tool call says to the person, in plain words. An agent names an MCP
 * tool `mcp__<server>__<tool>` (Claude Code) or `mcp.<server>.<tool>`
 * (Codex); that name is for the agent, never for the screen. Althar's own
 * tools read from a table ("Planning the task"); any other server's tool, or
 * one the table lacks, reads from its own name as words ("Searching issues").
 * The table, and how a row tenses a phrase, are @althar/words' (`words.errors.tool`).
 */

/** An MCP tool's server and tool, from the name an agent gives it; undefined for any other name. */
export const mcpNameOf = (name: string): { readonly server: string; readonly tool: string } | undefined => {
  const trimmed = name.trim()
  if (trimmed.startsWith('mcp__')) {
    const rest = trimmed.slice('mcp__'.length)
    const at = rest.indexOf('__', 1)
    if (at < 0) return undefined
    const server = rest.slice(0, at)
    const tool = rest.slice(at + 2)
    return /^[A-Za-z0-9_-]+$/.test(server) && /^[A-Za-z0-9_.-]+$/.test(tool) ? { server, tool } : undefined
  }
  if (trimmed.startsWith('mcp.')) {
    const [, server = '', ...tool] = trimmed.split('.')
    const joined = tool.join('.')
    return /^[A-Za-z0-9_-]+$/.test(server) && joined !== '' && /^[A-Za-z0-9_.-]+$/.test(joined) ? { server, tool: joined } : undefined
  }
  return undefined
}

/** A tool's own name as a phrase: `create_pull_request_review` is "Create pull request review". */
const phraseOfName = (tool: string): string => {
  const parts = tool
    .replace(/([a-z0-9])([A-Z])/g, '$1 $2')
    .toLowerCase()
    .split(/[^a-z0-9]+/)
    .filter((each) => each !== '')
  const phrase = parts.join(' ')
  return phrase === '' ? words.errors.tool.useATool : phrase.charAt(0).toUpperCase() + phrase.slice(1)
}

/** The phrase for a tool of a server: Althar's own from its table, any other from its name. */
const phraseOf = (server: string | undefined, tool: string): string =>
  (server === undefined || /^althar$/i.test(server) ? (words.errors.tool.althar as Readonly<Record<string, string>>)[tool] : undefined) ??
  phraseOfName(tool)

/** How far along a tool call is, as its words say it. */
export type ToolTense = 'plain' | 'running' | 'done'

/** A phrase set in a tense, as the locale says one: English sets its first word, where it is a verb the rows know. */
export const inTense = (phrase: string, tense: ToolTense): string => (tense === 'plain' ? phrase : words.errors.tool.tensed(phrase, tense))

/** The name of an MCP tool in plain words, or undefined where `name` is not an MCP tool's. */
export const toolWordsOf = (name: string, tense: ToolTense = 'plain'): string | undefined => {
  const named = mcpNameOf(name)
  if (named !== undefined) return inTense(phraseOf(named.server, named.tool), tense)
  // Codex says Althar's own tools by the server, `althar.propose_plan`; OpenCode as `althar_propose_plan`.
  const own = /^althar(?:[.:/]|_)(.+)$/i.exec(name.trim())
  return own === null ? undefined : inTense(phraseOf('althar', own[1]!), tense)
}

/** What an MCP call to a server's tool did, in plain words, from the tool's own name. */
export const toolPhrase = (server: string, tool: string, tense: ToolTense = 'plain'): string => inTense(phraseOf(server, tool), tense)

/** A title that is an MCP tool's raw name, said in plain words; any other title, as it is. */
export const plainTitle = (title: string): string => toolWordsOf(title) ?? title
