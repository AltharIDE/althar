import { type ApiRequest, type ApiResponse, ConnectorFailed, type Product, products, type ServiceApi } from '@althar/connectors'
import { Effect, Schema } from 'effect'
import type { SqlClient } from 'effect/sql'

import { Agents, type RuntimeConfig } from '../../store/instance/config'
import { forHost, forHostAnew } from '../../connections/codeHosts/credit'
import { Connections } from '../../connections/connections'
import { Errands, type FreshAction } from '../../connections/errands/errands'
import type { Instance } from '../../store/instance/instance'
import { Issues, readRefusal } from '../../connections/issues/issues'
import type { Reviews } from '../../workflow/reviews/reviews'
import { redactInProse } from '../../store/artifacts/diagnostics'
import { POOL } from '../../store/tools/toolDefinition'
import { ActionNotPerformed, ToolRefused } from '../../kit/errors/toolErrors'
import type { ToolAccess } from '../../agents/tools/toolServer'

export type Needs = Agents | Connections | Issues | Reviews | Errands | SqlClient.SqlClient | Instance | RuntimeConfig
export const refused = (message: string) => new ToolRefused({ message })

/** What went wrong, in its own words, or these where it says none: an agent is never answered with nothing. */
export const messageOr = (error: unknown, otherwise: string) =>
  error instanceof Error && error.message.trim() !== '' ? error.message : otherwise

/**
 * What every integration tool's definition says alike: it is the coordinator's and every lead's (ADR-097), an input it
 * can't read is said as not matching, and a call that fails says the service's own message.
 */
export const integration = {
  roles: POOL,
  unreadable: () => 'The arguments do not match this tool’s input.',
  failed: (error: unknown) => messageOr(error, 'The integration call failed.'),
}
export const Record = Schema.Record(Schema.String, Schema.Unknown)
export const Word = {
  message: Schema.optional(Schema.String),
  errand: Schema.optional(Schema.String),
  step: Schema.optional(Schema.String),
}
export const wordInput = {
  message: { type: 'string', description: 'The person’s message ID from read_turn, authorizing this write.' },
  errand: { type: 'string' },
  step: { type: 'string' },
}
export const connectionInput = {
  type: 'string',
  description: 'Connection ID from list_integrations; a unique product or workspace name also works.',
}
export const serialize = (answer: ApiResponse) => JSON.stringify(answer)

/** Resolve ambiguity explicitly: two workspaces never silently share an operation. */
export const connected = (named: string | undefined, kind?: 'host' | 'tracker' | 'linear') =>
  Effect.gen(function* () {
    const connections = yield* Connections
    const all = (yield* connections.list).filter(
      (one) =>
        one.state === 'ready' &&
        // One of a product this build doesn't know, made by a later Althar, is passed over: nothing here can ask it.
        Object.hasOwn(products, one.product) &&
        (kind === 'linear' ? one.product === 'linear' : kind === undefined || products[one.product][kind]),
    )
    const key = named?.trim().toLowerCase()
    const exact = all.find((one) => one.id === named)
    const matches =
      exact === undefined
        ? all.filter(
            (one) =>
              key === undefined ||
              [one.product, one.name, one.workspace?.key, one.workspace?.name, one.webUrl].some((value) => value?.toLowerCase() === key),
          )
        : [exact]
    const one = matches[0]
    if (one === undefined || matches.length !== 1)
      return yield* refused(`Name one connected ${kind ?? 'service'} with connection; list_integrations gives the IDs and workspaces.`)
    const adapters = yield* connections.adapters(one.id)
    if (adapters.api === undefined) return yield* refused('This connection has no authenticated API transport.')
    return { ...adapters, api: adapters.api, connection: one }
  })

export const issueAt = (projectId: string, issue: string) =>
  Effect.gen(function* () {
    // That no tracker has it is said, as read_issue says it: these errors have no words of their own.
    const unread = (error: unknown) => refused(readRefusal(error, issue))
    const read = yield* (yield* Issues)
      .read(issue, projectId)
      .pipe(Effect.catchTags({ NotFound: unread, NotConnected: unread, NotAnIssue: unread }))
    const found = yield* connected(read.connectionId, 'tracker')
    return { ...found, issue: read.issue }
  })

export const ensureSuccess = (answer: ApiResponse) =>
  Effect.gen(function* () {
    const value = answer.body
    if (value !== null && typeof value === 'object')
      for (const result of Object.values(value))
        if (result !== null && typeof result === 'object' && 'success' in result && result.success === false)
          return yield* new ActionNotPerformed({ message: 'The service did not apply the requested change.' })
    return serialize(answer)
  })

/** What an agent writes, as its service gets it: new (`prose`), or in place of what was read there (`anew`). */
export const cleaned = Effect.map(Agents, ({ list }) => {
  const agents = list.map((entry) => entry.definition.name)
  return {
    prose: (text: string) => forHost(text, agents),
    anew: (read: string, text: string) => forHostAnew(read, text, agents),
  }
})

/** A value of a raw call without what looks like a credential in its texts, however deep; the rest of it as it is. */
export const withoutSecrets = (value: unknown): unknown => {
  if (typeof value === 'string') return redactInProse(value)
  if (Array.isArray(value)) return value.map(withoutSecrets)
  if (value === null || typeof value !== 'object') return value
  return Object.fromEntries(Object.entries(value).map(([key, one]) => [key, withoutSecrets(one)]))
}

/** A path without what looks like a credential in its query's values, where Trello takes a comment's words; one with none stays as written. */
const pathWithoutSecrets = (path: string) =>
  path.replace(/([?&][^=&#]*=)([^&#]*)/g, (all, name: string, value: string) => {
    let said: string
    try {
      said = decodeURIComponent(value.replaceAll('+', ' '))
    } catch {
      return all
    }
    const without = redactInProse(said)
    return without === said ? all : `${name}${encodeURIComponent(without)}`
  })

/** A comment of a GraphQL document, and the texts it holds: a block's, and a line's. */
const HELD = /#[^\n]*|"""(?:\\"""|[^])*?"""|"(?:\\.|[^"\\\n])*"/g

/** A GraphQL document without what looks like a credential in the texts it holds; nothing of it but a text is touched. */
const queryWithoutSecrets = (query: string) =>
  query.replace(HELD, (text) => {
    if (text.startsWith('#')) return text
    if (text.startsWith('"""')) return `"""${redactInProse(text.slice(3, -3))}"""`
    let said: unknown
    try {
      said = JSON.parse(text)
    } catch {
      return text
    }
    const without = withoutSecrets(said)
    return without === said ? text : JSON.stringify(without)
  })

/** A raw call an agent makes, as its service gets it. */
export const rawWithoutSecrets = <A extends ApiRequest>(request: A): A => ({
  ...request,
  ...(request.path === undefined ? {} : { path: pathWithoutSecrets(request.path) }),
  ...(request.query === undefined ? {} : { query: queryWithoutSecrets(request.query) }),
  ...(request.body === undefined ? {} : { body: withoutSecrets(request.body) }),
  ...(request.variables === undefined ? {} : { variables: withoutSecrets(request.variables) }),
})

/** Unknown writes stay uncertain. Without a typed read-back, a retry can never submit them twice. */
export const write = (
  name: string,
  access: ToolAccess,
  word: { readonly message?: string | undefined; readonly errand?: string | undefined; readonly step?: string | undefined },
  target: string,
  request: Readonly<Record<string, unknown>>,
  act: Effect.Effect<string, unknown, Needs>,
  read: Effect.Effect<FreshAction, unknown, Needs>,
) =>
  Effect.gen(function* () {
    const errands = yield* Errands
    const context = yield* Effect.context<Needs>()
    return yield* errands.execute(name, access, {
      ...(word.message === undefined ? {} : { messageId: word.message }),
      ...(word.errand === undefined ? {} : { errandId: word.errand }),
      ...(word.step === undefined ? {} : { step: word.step }),
      target,
      request,
      read: read.pipe(
        Effect.provideContext(context),
        Effect.mapError((error) => refused(messageOr(error, 'The target could not be read.'))),
      ),
      readBack: Effect.succeed({
        state: 'unknown',
        reason: 'The earlier write’s answer was lost. Read the service to reconcile it; this tool will not submit it twice.',
      }),
      act: () =>
        act.pipe(
          Effect.provideContext(context),
          Effect.mapError((error) =>
            error instanceof ActionNotPerformed
              ? error
              : error instanceof ConnectorFailed &&
                  ['rejected', 'forbidden', 'unauthorized', 'not_found', 'rate_limited'].includes(error.reason)
                ? new ActionNotPerformed({ message: messageOr(error, 'The service refused it.') })
                : refused(messageOr(error, 'The write’s answer is uncertain.')),
          ),
        ),
    })
  })

export const readyAccount = (api: ServiceApi, product: Product, account?: Effect.Effect<unknown, ConnectorFailed>) =>
  (
    account ??
    api.request(
      product === 'linear'
        ? { query: 'query { viewer { id } }' }
        : product === 'trello'
          ? { path: '/members/me' }
          : { path: product.startsWith('jira') ? '/myself' : '/user' },
    )
  ).pipe(Effect.as({ state: 'ready' as const }))
