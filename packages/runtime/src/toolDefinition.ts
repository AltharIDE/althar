import { Effect, Schema } from 'effect'

import type { AskedAction } from './Errands'
import { ToolRefused } from './toolErrors'
import { refusalWords } from './toolRefusal'
import type { ToolAccess, ToolPicture, ToolRole } from './ToolServer'

/*
 * What one of Althar's tools is (ToolServer.ts serves them): said once, in its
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
   * (Reviews.ts guards the lead's), whatever is added later.
   */
  readonly inReview?: boolean
  /**
   * Given to a lead's helper too: it reads, or works in the helper's folder. A helper ships nothing, asks nothing and starts
   * no helpers: it is refused every other tool (Helpers.ts guards the lead's), whatever is added later.
   */
  readonly inHelper?: boolean
  /** Leave potentially sensitive arguments out of Althar's tool-call observations. */
  readonly privateInput?: boolean
  /** Interrupt the call if the agent drops the connection. */
  readonly cancelWithRequest?: boolean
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

/** One of Althar's tools, as its area says it: everything about it in one place. */
type ToolDefinition<A, R> = Omit<ToolBase, typeof defined | 'roles'> & {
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
 * and anything the call fails with but a refusal is logged and said to the agent in words. Served with `serve`.
 */
export const defineTool = <A = void, R = never>(definition: ToolDefinition<A, R>): Tool<R> => {
  const { roles, decode, unreadable, failed, ...said } = definition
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
  const refused = (error: unknown) =>
    error instanceof ToolRefused
      ? Effect.fail(error)
      : Effect.andThen(
          Effect.logWarning(`Althar's tool ${definition.name} did not succeed`, error),
          Effect.fail(new ToolRefused({ message: typeof failed === 'function' ? failed(error) : refusalWords(error, failed) })),
        )
  const offered = typeof roles === 'string' ? [roles] : roles
  if ('action' in said) {
    const { action, ...base } = said
    return {
      ...base,
      roles: offered,
      kind: 'asked-for',
      action: (input: unknown, access: ToolAccess) =>
        Effect.flatMap(read(input), (value) => action(value, access)).pipe(Effect.catch(refused)),
    } as Tool<R>
  }
  const { call, ...base } = said
  return {
    ...base,
    roles: offered,
    call: (input: unknown, access: ToolAccess) => Effect.flatMap(read(input), (value) => call(value, access)).pipe(Effect.catch(refused)),
  } as Tool<R>
}
