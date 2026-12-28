import { ConnectorFailed } from '@althar/connectors'
import { Cause, Effect, Schema, type Scope } from 'effect'

import { redact } from '../artifacts/diagnostics'
import type { AskedAction } from '../../connections/errands/errands'
import { ToolRefused } from '../../kit/errors/toolErrors'
import { refusalWords } from './toolRefusal'
import type { ToolAccess, ToolPicture, ToolRole } from '../../agents/tools/toolServer'

/*
 * What one of Althar's tools is (agents/tools/toolServer.ts serves them): said once, in its
 * area, with `defineTool`. Its name and description, its input as the agent
 * reads it and as its call reads it, who is offered it, and what it does; the
 * server lists, decodes, words and guards it from that, so a new tool is one
 * definition and nothing else.
 */

/** Leads and the coordinator: one pool of tools (ADR-097). */
export const POOL: ReadonlyArray<ToolRole> = ['coordinator', 'lead']

/** Only defineTool makes a tool: one written out any other way isn't one. A type alone; nothing of it is there at run time. */
declare const defined: unique symbol

/** What a tool says of itself, and who is offered it: what the server lists and guards it by. */
interface ToolBase {
  readonly [defined]: true
  readonly name: string
  readonly description: string
  /** The input, as JSON Schema: what the agent reads of it. */
  readonly input: Readonly<Record<string, unknown>>
  /** Who is offered it. Leads and the coordinator share one pool of tools (ADR-097, `POOL`): it reads `access.role` where the two differ. */
  readonly roles: ReadonlyArray<ToolRole>
  /**
   * Given to the lead of a review of someone else's pull request too: it only
   * reads, or drafts that review. A review's lead is refused every other tool
   * (workflow/reviews/reviews.ts guards the lead's), whatever is added later.
   */
  readonly inReview?: boolean
  /**
   * Given to a lead's helper too: it reads, or works in the helper's folder. A helper ships nothing, asks nothing and starts
   * no helpers: it is refused every other tool (coordinator/helpers.ts guards the lead's), whatever is added later.
   */
  readonly inHelper?: boolean
  /**
   * Given to a chat with no project too, on the person's own computer: it is about no project, as a page, a picture or the
   * computer is. Such a chat is refused every other tool (workflow/tasks/computerChats.ts guards it), whatever is added later.
   */
  readonly inChat?: boolean
  /** Leave potentially sensitive arguments out of Althar's tool-call observations. */
  readonly privateInput?: boolean
  /** Interrupt the call if the agent drops the connection. */
  readonly cancelWithRequest?: boolean
  /**
   * How its area said its input is read and a failure of it worded. The server reads none of it, since the call does both:
   * tools.json is made of it (tests/agents/tools/toolCatalog.test.ts), which the Rust reads and words them by.
   */
  readonly worded: {
    readonly decode?: Schema.Codec<never, unknown> | ((input: unknown) => Effect.Effect<unknown, ToolRefused>)
    readonly unreadable?: (why: string) => string
    readonly failed?: string | ((error: unknown) => string)
  }
}

/**
 * A tool as the server serves it, from `defineTool`: its call given what the agent sent, and whatever it needs (`R`) given
 * by the module that serves it. Asked-for tools must supply a fresh read; the server owns authorization and receipts.
 */
export type Tool<R = never> = ToolBase &
  (
    | {
        readonly kind?: 'ordinary'
        readonly call: (input: unknown, access: ToolAccess) => Effect.Effect<string | ToolPicture, ToolRefused, R>
      }
    | {
        readonly kind: 'asked-for'
        readonly action: (input: unknown, access: ToolAccess) => Effect.Effect<AskedAction, ToolRefused, R>
      }
  )

/** What a tool's call needs, which the module that serves it gives it. */
export type ToolNeeds<T> = T extends Tool<infer R> ? R : never

/**
 * A call runs in no scope of the server's, as a tool's call never did: what it opens it closes, in a scope of its own
 * (`Effect.scoped`), rather than on the lifetime of the module that serves it.
 */
type ScopeFree<R> = [Extract<R, Scope.Scope>] extends [never]
  ? unknown
  : { readonly scope: 'A tool’s call needs no Scope: give what it opens a scope of its own, with Effect.scoped' }

/**
 * Whether a failure is a service's answer to what the agent asked, a refusal in all but name: a code host's or a
 * tracker's 401, 403, 404, 422 or 429, as an agent probing its API meets them. Anything else is Althar's own failing.
 */
const answered = (error: unknown) =>
  error instanceof ConnectorFailed &&
  (error.status === undefined || error.status < 500) &&
  error.reason !== 'unreachable' &&
  error.reason !== 'invalid_response'

/** What kind of failure it was, by its tag or its name: what the log keeps of it beside the words. */
const kindOf = (error: unknown) =>
  typeof error === 'object' && error !== null && '_tag' in error && typeof error._tag === 'string'
    ? error._tag
    : error instanceof Error
      ? error.name
      : typeof error

/**
 * A tool's failure in the log, kept as the agent's copy is at the edge: the words it was told, with what looks like a
 * credential taken out (store/artifacts/diagnostics.ts), never the error itself, which can carry a service's body or a header. A
 * service's answer goes at info, so an agent's probing doesn't fill a report's last errors; anything else at warning,
 * a defect with its stack, taken out of the same way.
 */
const logged = (tool: string, error: unknown, said: string, defect = false) => {
  const line = `Althar's tool ${tool} did not succeed: ${redact(said)}`
  const stack = defect && error instanceof Error && error.stack !== undefined ? [redact(error.stack)] : []
  return (answered(error) ? Effect.logInfo(line) : Effect.logWarning(line, ...stack)).pipe(
    Effect.annotateLogs({ tool, error: kindOf(error) }),
  )
}

/** One of Althar's tools, as its area says it: everything about it in one place. */
type ToolDefinition<A, R> = Omit<ToolBase, typeof defined | 'roles' | 'worded'> & {
  /** Who is offered it: a role, or several (`POOL`, the coordinator and leads). */
  readonly roles: ToolRole | ReadonlyArray<ToolRole>
  /**
   * How its input is read before the call, which is given what it reads: a schema to decode it with, or a reading of its
   * own that refuses with why. An input it can't read is refused, and the call isn't made. Without it, the call is given
   * nothing: a tool that takes no input.
   */
  readonly decode?: Schema.Codec<A, unknown> | ((input: unknown) => Effect.Effect<A, ToolRefused>)
  /** What the agent is told of an input the schema doesn't decode, given why: "Althar couldn't read that: …" unless said. */
  readonly unreadable?: (why: string) => string
  /**
   * What the agent is told where the call fails other than by refusing: the runtime's words for the error (toolRefusal.ts),
   * which say what didn't happen as `Althar could not do that` unless this says it another way; or words of its own.
   */
  readonly failed?: string | ((error: unknown) => string)
} & (
    | { readonly call: (input: A, access: ToolAccess) => Effect.Effect<string | ToolPicture, unknown, R> }
    | { readonly action: (input: A, access: ToolAccess) => Effect.Effect<AskedAction, unknown, R> }
  )

/**
 * Defines one of Althar's tools: its name and description, its input as the agent reads it and as the call reads it, who
 * is offered it, and what it does. Its call is given its input decoded; an input that doesn't decode is refused with why,
 * and anything the call fails with but a refusal, or dies of, is logged (`logged`) and said to the agent in words.
 * Served with `serve`.
 */
export const defineTool = <A = void, R = never>(definition: ToolDefinition<A, R> & ScopeFree<R>): Tool<R> => {
  const { roles, decode, unreadable, failed, ...said }: ToolDefinition<A, R> = definition
  const read: (input: unknown) => Effect.Effect<A, ToolRefused> =
    decode === undefined
      ? () => Effect.succeed(undefined as A)
      : Schema.isSchema(decode)
        ? (input) =>
            Schema.decodeUnknownEffect(decode)(input).pipe(
              Effect.mapError(
                (error) => new ToolRefused({ message: unreadable?.(error.message) ?? `Althar couldn't read that: ${error.message}` }),
              ),
            )
        : decode
  const refused = (error: unknown) => {
    if (error instanceof ToolRefused) return Effect.fail(error)
    const said = typeof failed === 'function' ? failed(error) : refusalWords(error, failed)
    return Effect.andThen(logged(definition.name, error, said), Effect.fail(new ToolRefused({ message: said })))
  }
  // What died, a failure an area made a defect of too, is in the log, as the agent is told ("what it did is in its log").
  const died = (cause: Cause.Cause<unknown>) => {
    const death = cause.reasons.find(Cause.isDieReason)
    if (death === undefined) return Effect.void
    const defect = Cause.isCause(death.defect) ? Cause.squash(death.defect) : death.defect
    const said =
      defect instanceof Error && defect.message !== '' ? defect.message : typeof defect === 'string' ? defect : refusalWords(defect)
    return logged(definition.name, defect, said, true)
  }
  const offered = typeof roles === 'string' ? [roles] : roles
  const worded = {
    ...(decode === undefined ? {} : { decode }),
    ...(unreadable === undefined ? {} : { unreadable }),
    ...(failed === undefined ? {} : { failed }),
  }
  if ('action' in said) {
    const { action, ...base } = said
    return {
      ...base,
      roles: offered,
      worded,
      kind: 'asked-for',
      action: (input: unknown, access: ToolAccess) =>
        Effect.flatMap(read(input), (value) => action(value, access)).pipe(Effect.catch(refused), Effect.tapCause(died)),
    } as Tool<R>
  }
  const { call, ...base } = said
  return {
    ...base,
    roles: offered,
    worded,
    call: (input: unknown, access: ToolAccess) =>
      Effect.flatMap(read(input), (value) => call(value, access)).pipe(Effect.catch(refused), Effect.tapCause(died)),
  } as Tool<R>
}
