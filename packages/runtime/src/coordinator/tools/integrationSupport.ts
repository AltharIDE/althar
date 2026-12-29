import { type ApiResponse, ConnectorFailed, type Product, products, type ServiceApi } from '@althar/connectors'
import { Effect, Schema } from 'effect'
import type { SqlClient } from 'effect/sql'

import type { RuntimeConfig } from '../../store/instance/config'
import { Connections } from '../../connections/connections'
import { Errands, type FreshAction } from '../../connections/errands/errands'
import type { Instance } from '../../store/instance/instance'
import { Issues } from '../../connections/issues/issues'
import type { Reviews } from '../../workflow/reviews/reviews'
import { POOL } from '../../store/tools/toolDefinition'
import { ActionNotPerformed, ToolRefused } from '../../kit/errors/toolErrors'
import type { ToolAccess } from '../../agents/tools/toolServer'

export type Needs = Connections | Issues | Reviews | Errands | SqlClient.SqlClient | Instance | RuntimeConfig
export const refused = (message: string) => new ToolRefused({ message })

/**
 * What every integration tool's definition says alike: it is the coordinator's and every lead's (ADR-097), an input it
 * can't read is said as not matching, and a call that fails says the service's own message.
 */
export const integration = {
  roles: POOL,
  unreadable: () => 'The arguments do not match this tool’s input.',
  failed: (error: unknown) => (error instanceof Error ? error.message : 'The integration call failed.'),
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
    const read = yield* (yield* Issues).read(issue, projectId)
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
        Effect.mapError((error) => refused(error instanceof Error ? error.message : 'The target could not be read.')),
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
              : error instanceof ConnectorFailed && ['rejected', 'forbidden', 'unauthorized', 'not_found'].includes(error.reason)
                ? new ActionNotPerformed({ message: error.message })
                : refused(error instanceof Error ? error.message : 'The write’s answer is uncertain.'),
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
