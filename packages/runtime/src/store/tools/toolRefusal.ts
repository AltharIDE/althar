import { redact, redactCredentials } from '../artifacts/diagnostics'
import { ToolRefused } from '../../kit/errors/toolErrors'
import { sentence, words } from '../words/words'

/*
 * What an agent hears when one of Althar's tools fails: the runtime's own words for it, never only the kind of error
 * ("ApiError"), so it can act on the reason or tell the person, rather than read it out of the log.
 */

/** What words() says of an error it has no words for. */
const NO_WORDS = "Althar's runtime couldn't do that"

/** An error's own message, where it carries one: a tagged error's, or an Error's. */
const ownMessage = (error: unknown): string | undefined => {
  const message =
    typeof error === 'object' && error !== null && 'message' in error && typeof error.message === 'string' ? error.message.trim() : ''
  // An error's own message is the runtime's raw text, not words Althar chose: every kind of credential comes out of it.
  return message === '' ? undefined : redact(message)
}

/**
 * Why it failed, in a sentence for the agent: the window's words for it, else its own message, else that the log has it;
 * whichever it is, with any credential in it taken out (store/artifacts/diagnostics.ts), as it goes to the agent and its transcript.
 * `failed` says what didn't happen, where the tool says it its own way ("Althar could not run the setup").
 */
export const refusalWords = (error: unknown, failed = 'Althar could not do that'): string => redactCredentials(worded(error, failed))

/** The same, before secrets are taken out of it: a refusal's and a formatted error's words can carry a service's own text. */
const worded = (error: unknown, failed: string): string => {
  if (error instanceof ToolRefused) return error.message
  const said = words(error, (agentId) => agentId)
  if (said.reason !== 'Unknown' && !said.message.startsWith(NO_WORDS)) return said.message
  const own = ownMessage(error)
  return own === undefined
    ? `${failed}, and what it did is in its log. Try again, or tell the person.`
    : `${failed}: ${sentence(own)} Try again, or tell the person.`
}

/**
 * Why it failed, for the person, who reads what a press of theirs came to on its card: Althar's words for it where it has any,
 * else that the log has it, never the error's own, as a database's.
 */
export const personsWords = (error: unknown): string => {
  if (error instanceof ToolRefused) return error.message
  const said = words(error, (agentId) => agentId)
  return said.reason !== 'Unknown' && !said.message.startsWith(NO_WORDS)
    ? said.message
    : 'Althar could not do that, and what it did is in its log. Try again.'
}

/** A tool's failure as the refusal its agent reads. */
export const toolRefusalOf = (error: unknown, failed?: string): ToolRefused =>
  error instanceof ToolRefused ? error : new ToolRefused({ message: refusalWords(error, failed) })
