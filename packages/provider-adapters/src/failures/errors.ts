import { Schema } from 'effect'

/** The agent could not be started: the command is missing, or it failed to launch. */
export class AgentStartFailed extends Schema.TaggedError<AgentStartFailed>()('AgentStartFailed', {
  command: Schema.String,
  reason: Schema.String,
}) {
  /** So a pretty-printed cause, as a log's, says why after `AgentStartFailed:`. */
  override get message() {
    return this.reason
  }
}

/** The agent's process exited, or its connection closed, while Althar still needed it. */
export class AgentExited extends Schema.TaggedError<AgentExited>()('AgentExited', {
  code: Schema.NullOr(Schema.Number),
  signal: Schema.NullOr(Schema.String),
  stderr: Schema.String,
  /** Why it went, where Althar knows better than its exit says (`ProcessExit.reason`). */
  reason: Schema.optional(Schema.String),
}) {
  /** How it went, for a log: what it wrote stays in `stderr`, which may carry what a log mustn't until redacted. */
  override get message() {
    const how = this.signal !== null ? ` on ${this.signal}` : this.code !== null ? ` with code ${this.code}` : ''
    return `The agent exited${how}.${this.reason === undefined ? '' : ` ${this.reason}`}`
  }
}

/** A request to the agent failed, classified as in docs/architecture/03's failure table. */
export class AgentRequestFailed extends Schema.TaggedError<AgentRequestFailed>()('AgentRequestFailed', {
  method: Schema.String,
  failure: Schema.Literals(['usage_limit', 'context_full', 'session_lost', 'auth_required', 'invalid_request', 'transient', 'unknown']),
  message: Schema.String,
  resetsAt: Schema.optional(Schema.String),
  /** The agent's whole answer, its code and all its data (`rawOf`), for the log: never shown as it is. */
  raw: Schema.optional(Schema.String),
}) {}

/** The agent does not offer a mode or option value Althar asked for. */
export class OptionUnavailable extends Schema.TaggedError<OptionUnavailable>()('OptionUnavailable', {
  configId: Schema.String,
  value: Schema.String,
  available: Schema.Array(Schema.String),
}) {
  override get message() {
    return `${this.configId} has no value ${this.value}; it offers ${this.available.join(', ') || 'none'}.`
  }
}

/** A prompt arrived while the session's current turn was still running. One turn runs at a time; interrupt it first. */
export class TurnInProgress extends Schema.TaggedError<TurnInProgress>()('TurnInProgress', {
  sessionId: Schema.String,
}) {}
