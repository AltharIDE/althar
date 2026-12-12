/*
 * What a start that goes on says it is doing, in plain words (DEV-288): the step
 * the runtime recorded as an agent's session started, as the line over a turn that
 * waits for its agent says it, and as a start that failed says where.
 */

/** The steps of a session's start, in the order they are taken. */
export const START_STEPS = ['agent', 'sign_in', 'servers', 'session', 'model'] as const
export type StartStepName = (typeof START_STEPS)[number]

/** The person's MCP servers the start is loading: how many, and which the agent hasn't said are up yet, where it says. */
export interface StartServers {
  readonly total: number
  /** Their names, in the order they were given, still loading; absent where the agent doesn't report each one. */
  readonly waiting?: ReadonlyArray<string>
}

/** What the line over a starting turn says of the step: "Starting Claude Code", "Waiting for the Sentry MCP server". */
export const startStepWords = (step: StartStepName, agentName: string, servers?: StartServers): string => {
  switch (step) {
    case 'agent':
      return `Starting ${agentName}`
    case 'sign_in':
      return `Signing in to ${agentName}`
    case 'servers': {
      const one = servers?.waiting?.length === 1 ? servers.waiting[0] : undefined
      if (one !== undefined) return `Waiting for the ${one} MCP server`
      const total = servers?.total ?? 0
      return total === 1 ? 'Loading 1 MCP server' : `Loading ${total} MCP servers`
    }
    case 'session':
      return 'Opening the session'
    case 'model':
      return 'Setting the model and effort'
  }
}

/** Where a start that failed stopped, as a sentence that opens its cause: "It failed while opening the session." */
export const startFailedWords = (step: StartStepName, agentName: string, servers?: StartServers): string => {
  // Its title already says it couldn't start: this says it was launching, not that it was starting.
  // Where its agent doesn't say each server's progress, loading them is part of opening the session, which is all that is known.
  const opening = step === 'servers' && servers?.waiting === undefined
  const doing = step === 'agent' ? `Launching ${agentName}` : startStepWords(opening ? 'session' : step, agentName, servers)
  return `It failed while ${doing.charAt(0).toLowerCase()}${doing.slice(1)}.`
}
