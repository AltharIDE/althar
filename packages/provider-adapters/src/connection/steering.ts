import type * as acp from '@agentclientprotocol/sdk'

/*
 * Words said to an agent in the turn it is at, without stopping it: steering (docs/architecture/03). ACP has no request
 * for it; Claude Code's and Codex's adapters take one of their own, `_session/steering`, and say so in `initialize`'s
 * `_meta.steering.supported`. Althar asks them never to start a turn with the words (`idleBehavior: promptRequired`):
 * where no turn can take them, the agent says so and the words stay Althar's, to say as a prompt of its own.
 */

/** The request that steers a turn, and what it is sent. */
export const steeringMethod = '_session/steering'

export interface SteerRequest {
  readonly sessionId: string
  readonly prompt: ReadonlyArray<acp.ContentBlock>
  readonly _meta: { readonly steering: { readonly idleBehavior: 'promptRequired' } }
}

/**
 * What the agent did with the words: `injected` into the turn running, which goes on to answer them; `promptRequired`, no
 * turn there to take them; `startedNewTurn`, a turn of its own begun with them, as an adapter that doesn't know
 * `promptRequired` does; `failed`, as codex-acp answers a steer it couldn't make.
 */
export interface SteerResponse {
  readonly outcome?: string
}

/** Whether the agent has the words: in the turn running, or in a turn it began with them itself. Never to be said again. */
export const steeredIn = (response: SteerResponse): boolean => response.outcome === 'injected' || response.outcome === 'startedNewTurn'
