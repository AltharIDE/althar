import { afterOpen, startup } from '../kit/background/startup'
import { createServer, type Server } from 'node:http'
import type { AddressInfo } from 'node:net'
import { homedir } from 'node:os'

import {
  type Account,
  type AdapterOptions,
  type AccessLine,
  addressOf,
  authorizeUrl,
  awaitDeviceFlow,
  type CodeHost,
  ConnectorFailed,
  type Credential,
  exchangeCode,
  hostedOf,
  identify,
  type KnownHosts,
  type LinkRef,
  makePkce,
  makeServiceApi,
  parseLink,
  parseRemote,
  plainPage,
  type Product,
  productInfo,
  type ProductInfo,
  products,
  refreshToken,
  type RemoteRef,
  type Service,
  type ServiceApi,
  SignInEnded,
  startDeviceFlow,
  type TokenSet,
  type Tracker,
  type Workspace,
} from '@althar/connectors'
import { type ActorId, Ids, newId, type ProjectId } from '@althar/domain'
import { Cause, Clock, Context, Deferred, Duration, Effect, Exit, Fiber, Layer, Option, Schema, Semaphore } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient, type SqlError } from 'effect/sql'
import type { Ledger } from '@althar/persistence-sqlite'

import { contained } from '../store/instance/failures'
import { type CliTool, Connectors } from '../store/instance/config'
import { NotFound } from '../kit/errors/errors'
import { forkOf } from '../kit/git/forks'
import { git, namedRemotes } from '../kit/git/git'
import { reachedRemote } from '../kit/git/sshHosts'
import { Instance } from '../store/instance/instance'
import { change, fact, timestamp } from '../store/records/records'
import { Secrets, SecretsUnavailable } from './secrets'

/*
 * Connections to code hosts and trackers (docs/architecture/06, ADR-011): a
 * person's sign-in to a service, on this device. Signing in is the service's
 * own, where it gives a desktop app a token without a secret (GitHub's
 * device flow, Linear's browser sign-in with PKCE), or a token the person
 * pastes. The token goes to the keychain; the store keeps which product,
 * which instance, which account, and the name the token is kept under.
 *
 * An adapter asks for its credential on each call: a token about to expire is
 * renewed first, one at a time per connection. A service refusing the token
 * once isn't taken at its word: Althar looks again, once for however many
 * calls were refused together, and only a token refused again, or gone from
 * the keychain, is no good. A connection made with gh's or glab's sign-in
 * then takes the tool's again, since the tool may have replaced its token;
 * otherwise it needs its person to sign in again, and says so, and why.
 * Althar's own keychain or store failing it is no refusal: the call can be
 * tried again, and the connection stays as it was.
 */

/** No connection reaches what was asked for: a product no one connected, or an instance. */
export class NotConnected extends Schema.TaggedError<NotConnected>()('NotConnected', {
  product: Schema.String,
  /** What it was for: a repository's remote, a link. */
  what: Schema.String,
}) {}

/** The product has no browser sign-in here: Althar's app isn't registered with it, so it takes a pasted token. */
export class SignInUnavailable extends Schema.TaggedError<SignInUnavailable>()('SignInUnavailable', {
  product: Schema.String,
}) {}

/** A command-line tool isn't signed in to the host here, so there is no sign-in of its to take. */
export class CliSignedOut extends Schema.TaggedError<CliSignedOut>()('CliSignedOut', {
  tool: Schema.String,
  host: Schema.String,
}) {}

/**
 * An address gh's or glab's sign-in isn't given to: one not over HTTPS, or
 * not an instance Althar knows of (the hosted service at its own address, a
 * server connected, or one a project's remote names that answered).
 */
export class CliElsewhere extends Schema.TaggedError<CliElsewhere>()('CliElsewhere', {
  tool: Schema.String,
  address: Schema.String,
}) {}

/** A token for another account than the connection it was to sign in again. */
export class OtherAccount extends Schema.TaggedError<OtherAccount>()('OtherAccount', {
  product: Schema.String,
  /** Who the token is for. */
  login: Schema.String,
  /** Who the connection signs in as. */
  expected: Schema.String,
}) {}

/**
 * A browser sign-in that reaches none of the projects' repositories its account's working connection reaches: that
 * connection's sign-in stays, rather than one that would lose them.
 */
export class WouldLoseReach extends Schema.TaggedError<WouldLoseReach>()('WouldLoseReach', {
  product: Schema.String,
  message: Schema.String,
  install: Schema.NullOr(Schema.String),
}) {}

/** The keychain keeps no token for a connection, or none Althar can read. */
class NoToken extends Schema.TaggedError<NoToken>()('NoToken', { message: Schema.String }) {}

/** A connection signed in again or removed while Althar looked at its sign-in: what the look found is no longer its to write. */
class MovedOn extends Schema.TaggedError<MovedOn>()('MovedOn', {}) {}

/**
 * What a second look at a refused sign-in found: it works (a tool's sign-in
 * taking over, where the token was a copy of it, or the connection signed in
 * again meanwhile), it is no good and the connection is out, or Althar
 * couldn't tell.
 */
type Look = 'works' | 'out' | 'unsure'

/** What gh or glab had for a connection whose copy of its sign-in stopped working. */
type CliSaid = 'taken' | 'signed_out' | 'same_token' | 'other_account' | 'refused' | 'moved' | 'unsure'

/** A project's repositories on an instance of a service, as their remotes name them. */
export interface Place {
  readonly product: Product
  readonly webUrl: string
  readonly project: string
  /** The remote that names it, where git was asked: origin. */
  readonly remote: string | null
  /** The repositories' paths there: northwind/meridian-api. */
  readonly repositories: ReadonlyArray<string>
}

/** A command-line tool's sign-in on this device, for an instance. */
export interface CliSignIn {
  readonly product: Product
  readonly webUrl: string
  readonly tool: CliTool
  readonly account: string
  readonly scopes: ReadonlyArray<string> | null
}

/** What connecting a service starts from. */
export interface Guide {
  readonly service: Service
  readonly places: ReadonlyArray<Place>
  readonly clis: ReadonlyArray<CliSignIn>
  readonly email: { readonly address: string; readonly project: string | null } | null
  readonly tokenPages: ReadonlyArray<{ readonly product: Product; readonly webUrl: string; readonly url: string }>
}

/** What answered at an address, and where a token is made there. */
export interface Found {
  readonly product: Product | null
  readonly webUrl: string
  readonly reason: 'invalid' | 'unreachable' | 'other' | null
  readonly tokenPage: string | null
}

/** What a connection can do, as its service says. */
export interface Check {
  readonly connectionId: string
  readonly lines: ReadonlyArray<AccessLine>
  readonly expiresAt: string | null
  readonly renews: boolean
  readonly settings: string
}

export interface ConnectionInfo {
  readonly id: string
  readonly product: Product
  readonly name: string
  readonly webUrl: string
  readonly account: { readonly id: string; readonly login: string; readonly name: string | null }
  readonly auth: 'device_flow' | 'pkce' | 'token'
  readonly state: 'ready' | 'reauth_required'
  /** The workspace its sign-in reaches, where it reaches only one (ADR-059); null where it doesn't, or isn't known yet. */
  readonly workspace: Workspace | null
}

export type SignInStart =
  | {
      readonly flowId: string
      readonly kind: 'device'
      readonly userCode: string
      readonly verificationUri: string
      readonly expiresAt: string
    }
  | { readonly flowId: string; readonly kind: 'browser'; readonly url: string }

export type SignInState =
  | { readonly state: 'waiting' }
  | { readonly state: 'done'; readonly connectionId: string }
  | {
      readonly state: 'ended'
      readonly reason: 'denied' | 'expired' | 'failed'
      readonly message: string
      /** Where Althar's app is installed, where that is what the sign-in lacked. */
      readonly install?: string
    }

/** What the keychain holds for a connection. */
const Stored = Schema.Union([
  Schema.Struct({
    kind: Schema.Literal('oauth'),
    accessToken: Schema.String,
    refreshToken: Schema.NullOr(Schema.String),
    expiresAt: Schema.NullOr(Schema.String),
    // The scopes the service said it gave, where it said; none in those kept before.
    scope: Schema.optional(Schema.NullOr(Schema.String)),
  }),
  Schema.Struct({
    kind: Schema.Literal('token'),
    token: Schema.String,
    user: Schema.NullOr(Schema.String),
    // The API key the token was made for, where its product wants one (Trello's); none in those kept before.
    key: Schema.optional(Schema.NullOr(Schema.String)),
  }),
])
type Stored = typeof Stored.Type

/**
 * The credential a kept secret makes: an OAuth token is sent as a bearer; a
 * pasted one as its product sends them (a bearer, a key as it is, with the
 * account's email, or with the API key it was made for).
 */
export const credentialFor = (kind: Credential['kind'], kept: Stored): Credential => {
  if (kept.kind === 'oauth') return { kind: 'bearer', token: kept.accessToken }
  return kind === 'basic'
    ? { kind, user: kept.user ?? '', token: kept.token }
    : kind === 'app'
      ? { kind, key: kept.key ?? '', token: kept.token }
      : { kind, token: kept.token }
}

/** The scopes a kept OAuth token was given, as its service said them, space or comma between; null where it didn't say. */
const scopesOf = (kept: Stored): ReadonlyArray<string> | null =>
  kept.kind !== 'oauth' || kept.scope == null ? null : kept.scope.split(/[\s,]+/).filter((scope) => scope !== '')

interface Row {
  readonly id: string
  readonly product: Product
  readonly webUrl: string
  readonly apiUrl: string
  readonly accountLogin: string
  readonly accountName: string | null
  readonly accountId: string
  readonly auth: ConnectionInfo['auth']
  /** The tool whose sign-in the token is a copy of; `none` where it was signed in otherwise; null where it was made before Althar noted it. */
  readonly cli: CliTool | 'none' | null
  readonly credentialRef: string
  readonly state: 'ready' | 'reauth_required' | 'removed'
  readonly revision: number
  /** The workspace its sign-in reaches, by the key its links carry; null where it reaches more, or was made before Althar noted it. */
  readonly workspaceKey: string | null
  readonly workspaceName: string | null
}

/** A connection's workspace, as it is kept. */
const workspaceOf = (row: Pick<Row, 'workspaceKey' | 'workspaceName'>): Workspace | null =>
  row.workspaceKey === null ? null : { key: row.workspaceKey, name: row.workspaceName ?? row.workspaceKey }

/** Who a connection signs in as, and where, where a sign-in reaches one workspace: mate in FNT. */
const whoIn = (login: string, workspace: Workspace | null | undefined) => (workspace == null ? login : `${login} in ${workspace.name}`)

/** A token is renewed this long before it expires. */
const RENEW_BEFORE = Duration.minutes(5)

/** How long after gh or glab says it has no sign-in it is asked once more. */
const CLI_AGAIN = Duration.seconds(1)
/** A browser sign-in waits this long for the person. */
const BROWSER_WAIT = Duration.minutes(10)
/** How long a sign-in that ended is kept for its window to read. */
const FLOW_KEPT = Duration.minutes(10)

type Store = SqlClient.SqlClient | Instance | Ledger | SecureRandom.SecureRandom | Secrets | Connectors

/** Where a repository's remote is, as Althar reads it without asking the host. */
export interface RemotePlace {
  /** The host's name: github.com. */
  readonly host: string
  /** The repository's path there: under the instance's own path, where a code host is known. */
  readonly path: ReadonlyArray<string>
  /** The code host there, where Althar knows one: by its hosted service, or an instance the person connected; and whether it is the hosted service. */
  readonly code: { readonly product: Product; readonly name: string; readonly hosted: boolean } | null
  /** The repository's page there; null where no code host is known. */
  readonly url: string | null
  /** The connection to it there: one signed in, else one that needs signing in again; null where there is none. */
  readonly connection: ConnectionInfo | null
  /** A company's own server no one connected, found by asking it: its address, as connecting it keeps it. */
  readonly server?: string
}

/**
 * A repository's path on its code host, and its page there. A remote repeats
 * an instance's own path (a server at example.org/git), which the path is
 * read under; from there its page is as the host's adapter lays it out
 * (`hosting.page`): Bitbucket Data Center's is a project's repository,
 * whatever its remote says (`scm/prj/api` over HTTPS), or a person's own.
 */
export const pageOf = (product: Product, web: string, path: ReadonlyArray<string>) => {
  const base = web.replace(/\/+$/, '')
  let under: ReadonlyArray<string> = []
  try {
    under = new URL(base).pathname.split('/').filter((segment) => segment !== '')
  } catch {
    // A connection's address is checked when it is made; a hosted one is Althar's own.
  }
  const own = under.every((segment, at) => path[at]?.toLowerCase() === segment.toLowerCase()) ? path.slice(under.length) : path
  return (productInfo(product)?.hosting?.page ?? plainPage)(base, own)
}

export interface Adapters {
  readonly host?: CodeHost
  readonly tracker?: Tracker
  readonly api?: ServiceApi
}

export class Connections extends Context.Service<
  Connections,
  {
    /** The connections on this device, and the products a person can connect. */
    readonly list: Effect.Effect<ReadonlyArray<ConnectionInfo>, unknown>
    readonly products: ReadonlyArray<ProductInfo & { readonly browserSignIn: boolean }>
    /** Starts the service's own sign-in; with a connection, to sign that one in again, for its own account only. */
    startSignIn(input: {
      readonly product: Product
      readonly webUrl?: string
      readonly connectionId?: string
      readonly actorId: ActorId
    }): Effect.Effect<SignInStart, unknown>
    signIn(flowId: string): Effect.Effect<SignInState, NotFound>
    cancelSignIn(flowId: string): Effect.Effect<void>
    /** Connects with a pasted token; with a connection, signs it in again, keeping its address, email and key, for its own account. */
    connectToken(input: {
      readonly product: Product
      readonly webUrl?: string
      readonly user?: string
      readonly key?: string
      readonly token: string
      readonly connectionId?: string
      readonly actorId: ActorId
    }): Effect.Effect<ConnectionInfo, unknown>
    /** Connects with gh's or glab's sign-in on this device, taking a copy of its token. */
    connectCli(input: {
      readonly product: Product
      readonly webUrl: string
      readonly connectionId?: string
      readonly actorId: ActorId
    }): Effect.Effect<ConnectionInfo, unknown>
    /** Where the projects' code is: on the hosted services and servers already connected, as their stored remotes say. */
    readonly places: Effect.Effect<ReadonlyArray<Place>, unknown>
    /** What connecting a service starts from, each server the projects' remotes name asked what it is. */
    guide(service: Service): Effect.Effect<Guide, unknown>
    /** Which of a service's products answers at an address. */
    findServer(service: Service, typed: string): Effect.Effect<Found, unknown>
    /** Asks the service what a connection can do. */
    check(connectionId: string, project?: string): Effect.Effect<Check, unknown>
    /**
     * Why the host refused a push to a repository with a connection's sign-in, as far as it says when asked again: the
     * account's role there, the sign-in itself while the account may push, or null where the host doesn't establish which.
     */
    pushCause(connectionId: string, path: ReadonlyArray<string>): Effect.Effect<'role' | 'token' | null>
    /**
     * Removes the connection once nothing it reads for is under way: what
     * reads through it with `whileThere` then ends first, and none starts after.
     */
    remove(connectionId: string, actorId: ActorId): Effect.Effect<void, unknown>
    /**
     * Runs `effect`, which reads through the connection and acts on what it
     * read, unless the connection is removed or being removed: then nothing,
     * and none. A removal waits for one under way to end, so what it read is
     * acted on whole, before it, or not at all.
     */
    whileThere<A, E, R>(connectionId: string, effect: Effect.Effect<A, E, R>): Effect.Effect<Option.Option<A>, unknown, R>
    /** A connection's adapters, signed in through it. */
    adapters(connectionId: string): Effect.Effect<Adapters & { readonly info: ConnectionInfo }, unknown>
    /**
     * The code host a repository's remotes are on, through a ready connection
     * that reaches it. With `fromCli`, where none there is ready, one that
     * needs signing in again and was made with gh's or glab's sign-in takes
     * the tool's again, where the tool has one that works for its account.
     * `remote` is the one of them it was reached through, as given.
     */
    hostOf(
      remotes: ReadonlyArray<string>,
      options?: { readonly fromCli?: boolean },
    ): Effect.Effect<
      { readonly connectionId: string; readonly host: CodeHost; readonly path: ReadonlyArray<string>; readonly remote: string } | null,
      unknown
    >
    /**
     * Where a remote is: the host, the repository's path there, the code host
     * Althar knows there, and the connection that reaches it, signed in or
     * needing it again; null for a remote that names no host, such as a folder.
     * A company's own server no one connected is known once it was asked
     * what it is (`learnServers`), or connecting it was.
     */
    placeOf(remote: string): Effect.Effect<RemotePlace | null, unknown>
    /**
     * Asks each host these remotes name that Althar knows no code host on
     * which of the code hosts answers there, as connecting does, without
     * signing in: a company's own GitLab no one connected yet, say. Each
     * host is asked once a launch. True where one answered that wasn't
     * known before, so where a remote is reads otherwise now.
     */
    learnServers(remotes: ReadonlyArray<string>): Effect.Effect<boolean, unknown>
    /**
     * A remote with its host as Althar knows it, to look it up or match a
     * link with: `github.com` for an SSH alias such as `github.com-work`
     * (kit/git/sshHosts.ts). Never kept, nor given to git.
     */
    reached(remote: string): Effect.Effect<string, unknown>
    /** What a link points at, and the connection that reaches it; null for a link no connection reaches. */
    resolve(link: string): Effect.Effect<({ readonly connectionId: string; readonly ref: LinkRef } & Adapters) | null, unknown>
    /** Every ready tracker: each connection's, with the workspace it reaches where it reaches one, for listing someone's issues. */
    readonly trackers: Effect.Effect<
      ReadonlyArray<{
        readonly connectionId: string
        readonly product: Product
        readonly workspace: Workspace | null
        readonly tracker: Tracker
      }>,
      unknown
    >
  }
>()('@althar/runtime/Connections') {
  static readonly layer: Layer.Layer<Connections, never, Store> = Layer.effect(
    Connections,
    Effect.gen(function* () {
      const context = yield* Effect.context<Store>()
      // What runs on its own, such as a second look at a refused sign-in, for as long as the runtime does.
      const scope = yield* Effect.scope
      const instance = yield* Instance
      const secrets = yield* Secrets
      const connectors = yield* Connectors
      const provide = <A, E>(effect: Effect.Effect<A, E, Store>) => Effect.provideContext(effect, context)
      const infoOf = (product: Product) => connectors.products.find((candidate) => candidate.product === product)

      const rows = Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        return yield* sql<Row>`
          SELECT id, product, web_url, api_url, account_login, account_name, account_id, auth, cli, credential_ref, state, revision, workspace_key, workspace_name
          FROM connections WHERE device_id = ${instance.deviceId} AND state <> 'removed' ORDER BY created_at`
      })

      const toInfo = (row: Row): ConnectionInfo => ({
        id: row.id,
        product: row.product,
        name: infoOf(row.product)?.name ?? row.product,
        webUrl: row.webUrl,
        account: { id: row.accountId, login: row.accountLogin, name: row.accountName },
        auth: row.auth,
        state: row.state === 'reauth_required' ? 'reauth_required' : 'ready',
        workspace: workspaceOf(row),
      })

      const rowOf = (connectionId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [row] = yield* sql<Row>`
            SELECT id, product, web_url, api_url, account_login, account_name, account_id, auth, cli, credential_ref, state, revision, workspace_key, workspace_name
            FROM connections WHERE id = ${connectionId}`
          return row === undefined || row.state === 'removed' ? yield* new NotFound({ kind: 'connection', id: connectionId }) : row
        })

      /** Whether a connection has changed since it was read as `row`: signed in again, needing it, or removed. */
      const movedOn = (row: Row) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [now] = yield* sql<Pick<Row, 'state' | 'revision'>>`SELECT state, revision FROM connections WHERE id = ${row.id}`
          return now === undefined || now.state === 'removed' || now.revision !== row.revision
        })

      /** A connection's state moves on, with a fact the window hears, and what more there is to say of why. */
      const moveTo = (row: Row, state: Row['state'], type: string, actorId: ActorId, said: Readonly<Record<string, unknown>> = {}) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          yield* sql.withTransaction(
            Effect.gen(function* () {
              const revision = yield* change('connections', row.id, { state, updatedAt: yield* timestamp })
              yield* fact({
                aggregateType: 'connection',
                aggregateId: row.id,
                revision,
                type,
                payload: { product: row.product, ...said },
                actorId,
              })
            }),
          )
        })

      /**
       * The token the keychain keeps for a connection: none there, or none Althar can read, is no token. A token sealed with a key
       * the keychain no longer holds is one of those, not the keychain being away: nothing will open it, so the sign-in is lost.
       */
      const stored = (row: Row) =>
        Effect.gen(function* () {
          const raw = yield* secrets
            .get(row.credentialRef)
            .pipe(
              Effect.mapError((error) =>
                error.unreadable === true ? new NoToken({ message: 'The keychain can no longer open the token' }) : error,
              ),
            )
          if (raw === null) return yield* new NoToken({ message: 'No token in the keychain' })
          return yield* Schema.decodeUnknownEffect(Schema.fromJsonString(Stored))(raw).pipe(
            Effect.mapError(() => new NoToken({ message: 'The keychain’s token is unreadable' })),
          )
        })

      /** No token, said as a service refusing one would say it. */
      const refusedFor =
        (row: Row) =>
        <E>(error: E): E | ConnectorFailed =>
          error instanceof NoToken ? new ConnectorFailed({ product: row.product, reason: 'unauthorized', message: error.message }) : error

      const credentialFrom = (product: Product, kept: Stored): Credential => credentialFor(infoOf(product)?.token.kind ?? 'bearer', kept)

      /**
       * What writes a connection's credential, one at a time per connection:
       * a renewal, so a rotated refresh token is never used twice; a sign-in,
       * a tool's sign-in taking over, and a removal, so none puts back a
       * token another has just replaced or removed.
       */
      const writing = new Map<string, Semaphore.Semaphore>()

      /**
       * What reads through a connection and acts on it holds a share of it
       * (`whileThere`); a removal says so first, then takes every share, so it
       * waits for those under way, and one taken after sees it and does nothing.
       */
      const ALL_SHARES = 1_000_000
      const shares = new Map<string, Semaphore.Semaphore>()
      const sharesOf = (connectionId: string) => {
        const known = shares.get(connectionId)
        if (known !== undefined) return known
        const made = Semaphore.makeUnsafe(ALL_SHARES)
        shares.set(connectionId, made)
        return made
      }
      /** How many removals of each connection are under way: shares are refused while any is, and taken again once none is. */
      const removing = new Map<string, number>()
      const writeLock = (connectionId: string) => {
        const known = writing.get(connectionId)
        if (known !== undefined) return known
        const made = Semaphore.makeUnsafe(1)
        writing.set(connectionId, made)
        return made
      }

      /** The tokens' renewal endpoint, for a product signed in through the browser. */
      const tokenUrlOf = (product: Product, webUrl: string) => {
        const browser = infoOf(product)?.browser
        return browser == null ? undefined : browser.kind === 'device' ? browser.tokenUrl(webUrl) : browser.tokenUrl
      }

      /**
       * The credential to call with now, renewed first when it is about to expire, and the kept token set it was made
       * from, so what is said of it (its scopes, its expiry) is the same token's.
       */
      const current = (
        connectionId: string,
      ): Effect.Effect<
        { readonly credential: Credential; readonly kept: Stored },
        ConnectorFailed | NoToken | SecretsUnavailable | NotFound | SqlError.SqlError,
        Store
      > =>
        Effect.gen(function* () {
          const row = yield* rowOf(connectionId)
          const made = (kept: Stored) => ({ credential: credentialFrom(row.product, kept), kept })
          const kept = yield* stored(row)
          if (kept.kind === 'token' || kept.expiresAt === null || kept.refreshToken === null) return made(kept)
          const now = yield* Clock.currentTimeMillis
          if (Date.parse(kept.expiresAt) - now > Duration.toMillis(RENEW_BEFORE)) return made(kept)
          return yield* writeLock(connectionId).withPermits(1)(
            Effect.gen(function* () {
              // Another call may have renewed it while this one waited.
              const again = yield* stored(row)
              if (again.kind === 'oauth' && again.expiresAt !== null && Date.parse(again.expiresAt) - now > Duration.toMillis(RENEW_BEFORE))
                return made(again)
              const clientId = connectors.clientIds[row.product]
              const tokenUrl = tokenUrlOf(row.product, row.webUrl)
              if (clientId === undefined || tokenUrl === undefined || again.kind !== 'oauth' || again.refreshToken === null)
                return yield* new ConnectorFailed({
                  product: row.product,
                  reason: 'unauthorized',
                  message: 'The token expired and can’t be renewed here',
                })
              const refresh = again.refreshToken
              // Once asked, a refresh token may be spent (Trello's are single-use): the renewal and its keeping finish
              // whatever becomes of the call that asked, which waits for them, and the request has a time of its own.
              return yield* Effect.uninterruptible(
                Effect.gen(function* () {
                  const renewed = yield* refreshToken({
                    product: row.product,
                    fetch: connectors.fetch,
                    tokenUrl,
                    clientId,
                    refreshToken: refresh,
                  })
                  // A renewal that doesn't say its scopes keeps those the sign-in was given.
                  const next = { ...renewed, scope: renewed.scope ?? again.scope ?? null }
                  yield* keep(row.credentialRef, next)
                  const sql = yield* SqlClient.SqlClient
                  yield* sql`UPDATE connections SET expires_at = ${renewed.expiresAt}, updated_at = ${yield* timestamp} WHERE id = ${row.id}`
                  return made({ kind: 'oauth', ...next })
                }),
              )
            }),
          )
        })

      /** The credential to call with now: renewed first when it is about to expire. */
      const credential = (connectionId: string) => Effect.map(current(connectionId), (now) => now.credential)

      const keep = (
        name: string,
        value: TokenSet | { readonly token: string; readonly user: string | null; readonly key: string | null },
      ) => secrets.set(name, JSON.stringify('accessToken' in value ? { kind: 'oauth', ...value } : { kind: 'token', ...value }))

      /** What a refusal said, for the record: the service's words and status, never a token. */
      const saidOf = (failure: ConnectorFailed) => ({ reason: failure.reason, status: failure.status ?? null, message: failure.message })

      /** Who a credential signs in as, asked of the service by the cheapest call it has, such as GitHub's `GET /user`. */
      const accountWith = (row: Row, credential: Credential): Effect.Effect<Account, ConnectorFailed | NotConnected> => {
        const made = infoOf(row.product)?.make?.({
          fetch: connectors.fetch,
          apiUrl: row.apiUrl,
          webUrl: row.webUrl,
          credential: Effect.succeed(credential),
        })
        return (made?.host ?? made?.tracker)?.account ?? Effect.fail(new NotConnected({ product: row.product, what: 'an account' }))
      }

      /**
       * A connection made with gh's or glab's sign-in takes the tool's again,
       * its own copy having stopped working: the tool may have replaced its
       * token since, signed in again or refreshed, or the service may have let
       * an older one go. Asked for only where the tool's sign-in may go, and
       * taken only for the connection's own account, and only while the
       * connection is as Althar read it. A ready one takes only a token other
       * than the one just refused; one already needing its person takes even
       * the same, where it works, as one signed out by a refusal the service
       * no longer makes. A GitHub connection made with gh before Althar noted
       * where its token came from is known by the token, an OAuth app's
       * (`gho_`), which no other way in gives it; one noted as signed in
       * otherwise, a pasted token among them, never is. Null for a connection
       * signed in otherwise.
       */
      const fromCli = (row: Row) =>
        Effect.gen(function* () {
          const kept = yield* stored(row).pipe(Effect.orElseSucceed(() => null))
          // The tokens only its command line makes, where they say so: gh's, of its OAuth app.
          const cli = productInfo(row.product)?.hosting?.cli
          const tool: CliTool | null =
            row.cli === 'none'
              ? null
              : (row.cli ?? (cli?.tokens !== undefined && kept?.kind === 'token' && kept.token.startsWith(cli.tokens) ? cli.tool : null))
          if (tool === null) return null
          const said = (what: CliSaid) => ({ tool, said: what })
          const webUrl = yield* cliDestination(row.product, row.webUrl)
          if (webUrl === null) return said('signed_out')
          const ask = connectors.cliToken(tool, hostnameOf(webUrl))
          // gh says it has no sign-in when it couldn't read its own keychain in time, as on a busy machine: it is asked once more, a moment later.
          const asked = yield* Effect.result(
            Effect.flatMap(ask, (token) => (token === null ? Effect.delay(ask, CLI_AGAIN) : Effect.succeed(token))),
          )
          if (asked._tag === 'Failure') {
            yield* Effect.logWarning(`Althar couldn’t ask ${tool} for its sign-in`, {
              connectionId: row.id,
              message: asked.failure.message,
            })
            return said('unsure')
          }
          const token = asked.success
          if (token === null) return said('signed_out')
          if (row.state === 'ready' && kept?.kind === 'token' && kept.token === token) return said('same_token')
          const taken = yield* Effect.result(
            save({
              product: row.product,
              webUrl,
              auth: 'token',
              cli: tool,
              secret: { token, user: null, key: null },
              actorId: instance.systemId,
              sameAs: { id: row.accountId, login: row.accountLogin, workspace: workspaceOf(row) },
              still: row,
            }),
          )
          if (taken._tag === 'Success') {
            yield* Effect.logInfo(`Took ${tool}’s sign-in again for ${row.accountLogin} at ${row.webUrl}`)
            return said('taken')
          }
          const error = taken.failure
          return said(
            error instanceof MovedOn
              ? 'moved'
              : error instanceof OtherAccount
                ? 'other_account'
                : error instanceof ConnectorFailed && error.reason === 'unauthorized'
                  ? 'refused'
                  : 'unsure',
          )
        })

      /**
       * A connection's sign-in is no good: it needs its person to sign in
       * again. Its fact says why: the call that was refused, the second look
       * that bore it out, and what gh or glab had, where the token was theirs.
       * Only as Althar found it: one signed in again or removed meanwhile is
       * left as it is now. Whether it was moved.
       */
      const signedOut = (
        row: Row,
        refused: ConnectorFailed,
        again: ConnectorFailed,
        cli: { readonly tool: CliTool; readonly said: CliSaid } | null,
      ) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const why = { refused: saidOf(refused), again: saidOf(again), cli }
          const moved = yield* sql.withTransaction(
            Effect.gen(function* () {
              if (yield* movedOn(row)) return false
              yield* moveTo(row, 'reauth_required', 'connection.reauth_required', instance.systemId, why)
              return true
            }),
          )
          if (!moved) return false
          adapterCache.delete(row.id)
          yield* Effect.logWarning(`${infoOf(row.product)?.name ?? row.product} needs signing in again`, { connectionId: row.id, ...why })
          return true
        })

      /**
       * Looks again at a connection's sign-in a service refused: its token
       * read afresh from the keychain, and the service asked who it signs in
       * as. Refused again, or gone from the keychain, the token is no good,
       * and a tool's sign-in takes over where the token was its copy;
       * otherwise the connection needs its person to sign in again. What keeps
       * Althar from telling, its keychain, the service or the tool not
       * answering, leaves the connection as it is; so does its person signing
       * it in again, or removing it, while Althar looked.
       */
      const look = (connectionId: string, refused: ConnectorFailed): Effect.Effect<Look, unknown, Store> =>
        Effect.gen(function* () {
          const row = yield* rowOf(connectionId)
          const name = infoOf(row.product)?.name ?? row.product
          if (row.state !== 'ready') return 'out' as const
          const fresh = yield* Effect.result(credential(connectionId))
          const asked = fresh._tag === 'Success' ? yield* Effect.result(accountWith(row, fresh.success)) : fresh
          if (asked._tag === 'Success') {
            yield* Effect.logInfo(`${name} refused Althar’s sign-in once, and took it on a second look`, {
              connectionId,
              refused: saidOf(refused),
            })
            return 'works' as const
          }
          const again = refusedFor(row)(asked.failure)
          if (!(again instanceof ConnectorFailed) || again.reason !== 'unauthorized') {
            yield* Effect.logWarning(`Althar couldn’t tell whether ${name} still takes its sign-in`, {
              connectionId,
              refused: saidOf(refused),
              again: again instanceof ConnectorFailed ? saidOf(again) : String(again),
            })
            return 'unsure' as const
          }
          const cli = yield* fromCli(row)
          if (cli?.said === 'taken' || cli?.said === 'moved') return 'works' as const
          if (cli?.said === 'unsure') return 'unsure' as const
          return (yield* signedOut(row, refused, again, cli)) ? ('out' as const) : ('works' as const)
        })

      /** The last look at each connection's sign-in: how many there have been, and what it found, once it has. */
      const looks = new Map<string, { readonly n: number; readonly found: Deferred.Deferred<Look> }>()

      /** How many looks at a connection's sign-in have begun: a call notes it as it is made. */
      const looksBegun = (connectionId: string) => Effect.sync(() => looks.get(connectionId)?.n ?? 0)

      /**
       * A service refused a connection's sign-in, on a call made after `seen`
       * looks had begun: what one look finds. A refusal while a look is under
       * way, or of a call made before the last look began, takes that look's
       * answer, so calls refused together are looked at once. Looks are
       * counted rather than timed, as a call and a look can begin in the same
       * millisecond. The look runs on its own, so a call given up on doesn't
       * cut it short for the others.
       */
      const confirm = (connectionId: string, refused: ConnectorFailed, seen: number) =>
        Effect.gen(function* () {
          const last = looks.get(connectionId)
          if (last !== undefined && (last.n > seen || !Deferred.isDoneUnsafe(last.found))) return yield* Deferred.await(last.found)
          const found = Deferred.makeUnsafe<Look>()
          looks.set(connectionId, { n: (last?.n ?? 0) + 1, found })
          const settle = (answer: Look) => Deferred.succeed(found, answer)
          yield* Effect.forkIn(
            provide(look(connectionId, refused)).pipe(
              Effect.catchCause((cause) =>
                Effect.as(Effect.logWarning('Althar couldn’t look again at a refused sign-in', cause), 'unsure' as const),
              ),
              // Cut short as the runtime stops, it found nothing either way.
              Effect.onExit((exit) => settle(exit._tag === 'Success' ? exit.value : 'unsure')),
            ),
            scope,
          )
          return yield* Deferred.await(found)
        })

      /** A refusal a second look didn't bear out: the connection still works, and the call can be tried again. */
      const unconfirmed = (refused: ConnectorFailed) =>
        new ConnectorFailed({ product: refused.product, reason: 'unreachable', message: refused.message })

      /**
       * An adapter whose every call refused as unauthorized has its
       * connection's sign-in looked at again (`confirm`). Found to work, the
       * call is made once more, with the token as it is now; found no good,
       * the refusal stands, and the connection needs signing in again. Where
       * Althar couldn't tell, the connection stays as it was, and the call
       * failed as one to try again: a caller hears `unauthorized` only of a
       * connection that needs its person. Each of an adapter's members is an
       * Effect or a function returning one (the models say so), which is what
       * makes wrapping them all alike sound.
       */
      const guarded = <T extends object>(adapter: T, connectionId: string): T => {
        const watch = <A, E, R>(effect: Effect.Effect<A, E, R>, again: boolean): Effect.Effect<A, E | ConnectorFailed, R> =>
          Effect.flatMap(looksBegun(connectionId), (seen) =>
            Effect.catch(effect, (error) =>
              error instanceof ConnectorFailed && error.reason === 'unauthorized'
                ? Effect.flatMap(confirm(connectionId, error, seen), (found) =>
                    found === 'out'
                      ? Effect.fail(error)
                      : found === 'works' && again
                        ? watch(effect, false)
                        : Effect.fail(unconfirmed(error)),
                  )
                : Effect.fail(error),
            ),
          )
        const wrapped: Record<string, unknown> = {}
        for (const [key, value] of Object.entries(adapter)) {
          wrapped[key] = Effect.isEffect(value)
            ? watch(value, true)
            : typeof value === 'function'
              ? (...args: ReadonlyArray<unknown>) => {
                  const result: unknown = value(...args)
                  return Effect.isEffect(result) ? watch(result, true) : result
                }
              : value
        }
        return wrapped as T
      }

      const adapterCache = new Map<string, Adapters>()
      const adaptersOf = (row: Row): Adapters => {
        const known = adapterCache.get(row.id)
        if (known !== undefined) return known
        const options: AdapterOptions = {
          fetch: connectors.fetch,
          apiUrl: row.apiUrl,
          webUrl: row.webUrl,
          credential: provide(credential(row.id)).pipe(
            Effect.catch((error) => {
              // A token gone from the keychain is refused, and looked at again before anyone is asked to sign in.
              const refused = refusedFor(row)(error)
              if (refused instanceof ConnectorFailed) return Effect.fail(refused)
              // A sign-in Althar can't open here, or its own store failing it, isn't one that stopped working: the connection keeps its state.
              const message =
                refused instanceof SecretsUnavailable
                  ? `Althar couldn’t open its sign-in: ${refused.reason}`
                  : `Althar couldn’t read its sign-in: ${String(refused)}`
              return Effect.andThen(
                Effect.logWarning(message, { connectionId: row.id }),
                Effect.fail(new ConnectorFailed({ product: row.product, reason: 'unreachable', message })),
              )
            }),
          ),
        }
        const made = infoOf(row.product)?.make?.(options)
        const adapters: Adapters = {
          api: guarded(makeServiceApi(row.product, options), row.id),
          ...(made?.host === undefined ? {} : { host: guarded(made.host, row.id) }),
          ...(made?.tracker === undefined ? {} : { tracker: guarded(made.tracker, row.id) }),
        }
        adapterCache.set(row.id, adapters)
        return adapters
      }

      /**
       * Adds a connection, or renews one for the same account, once its
       * credential has said who it signs in as; to sign one in again, only
       * for the account it was. It notes the tool whose sign-in the token is
       * a copy of, where it is one, and none where it was signed in otherwise.
       * Taking a tool's sign-in over for a connection read as `still`, it
       * keeps nothing once that has moved on (`MovedOn`): looked at, and the
       * token kept, while nothing else writes the connection's credential.
       */
      const save = (input: {
        readonly product: Product
        readonly webUrl: string
        readonly auth: ConnectionInfo['auth']
        readonly cli: CliTool | null
        readonly secret: TokenSet | { readonly token: string; readonly user: string | null; readonly key: string | null }
        readonly actorId: ActorId
        readonly sameAs?: { readonly id: string; readonly login: string; readonly workspace: Workspace | null }
        readonly still?: Row
      }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const info = infoOf(input.product)
          if (info?.make == null)
            return yield* new NotConnected({ product: input.product, what: 'a product Althar has no adapter for yet' })
          // The address as the product keeps it: a Jira Cloud site by its origin, whatever page of it was pasted.
          const webUrl = addressOf(info, input.webUrl)
          // Its API, where the address alone doesn't say it: a Jira Cloud site on its own domain has its API at its atlassian.net one.
          const apiUrl = info.apiAt === undefined ? info.apiFor(webUrl) : yield* info.apiAt(connectors.fetch, webUrl)
          const credential: Credential =
            'accessToken' in input.secret
              ? { kind: 'bearer', token: input.secret.accessToken }
              : credentialFrom(input.product, { kind: 'token', ...input.secret })
          const made = info.make({ fetch: connectors.fetch, apiUrl, webUrl, credential: Effect.succeed(credential) })
          const account: Account = yield* (
            (made.host ?? made.tracker)?.account ?? Effect.fail(new NotConnected({ product: input.product, what: 'an account' }))
          )
          // Signed in again, it is the same account, and in the same workspace where the connection knows its own.
          const elsewhere =
            input.sameAs?.workspace != null && account.workspace !== undefined && account.workspace.key !== input.sameAs.workspace.key
          if (input.sameAs !== undefined && (account.id !== input.sameAs.id || elsewhere))
            return yield* new OtherAccount({
              product: input.product,
              login: whoIn(account.login, account.workspace),
              expected: whoIn(input.sameAs.login, input.sameAs.workspace),
            })
          const at = yield* timestamp
          // The same account in the same workspace is renewed; in another, it is a connection beside it (ADR-059). One made
          // before Althar kept workspaces is this one's, and learns it.
          const workspace = account.workspace ?? null
          const [existing] = yield* sql<Row>`
            SELECT id, product, web_url, api_url, account_login, account_name, account_id, auth, cli, credential_ref, state, revision, workspace_key, workspace_name FROM connections
            WHERE device_id = ${instance.deviceId} AND product = ${input.product} AND web_url = ${webUrl} AND account_id = ${account.id}
              AND (workspace_key IS NULL OR workspace_key = ${workspace?.key ?? null}) AND state <> 'removed'
            ORDER BY workspace_key IS NULL LIMIT 1`
          const kept = workspace === null ? {} : { workspaceKey: workspace.key, workspaceName: workspace.name }
          const where = workspace === null ? {} : { workspace: workspace.key }
          // A browser sign-in over a connection that works by another sign-in replaces it only where it loses nothing.
          if (existing !== undefined && existing.state === 'ready' && input.auth !== 'token' && existing.auth !== input.auth)
            yield* keepsReach(existing, { product: input.product, webUrl, apiUrl, credential, auth: input.auth })
          const id = existing?.id ?? (yield* newId(Ids.connection))
          const credentialRef = existing?.credentialRef ?? id
          const movedOnFrom = input.still === undefined ? Effect.succeed(false) : movedOn(input.still)
          const expiresAt = 'accessToken' in input.secret ? input.secret.expiresAt : null
          const from = input.cli === null ? {} : { cli: input.cli }
          yield* writeLock(id).withPermits(1)(
            Effect.gen(function* () {
              if (yield* movedOnFrom) return yield* new MovedOn()
              yield* keep(credentialRef, input.secret)
              yield* sql.withTransaction(
                Effect.gen(function* () {
                  if (yield* movedOnFrom) return yield* new MovedOn()
                  if (existing === undefined) {
                    yield* sql`INSERT INTO connections ${sql.insert({
                      id,
                      deviceId: instance.deviceId,
                      product: input.product,
                      webUrl,
                      apiUrl,
                      accountId: account.id,
                      accountLogin: account.login,
                      accountName: account.name,
                      auth: input.auth,
                      cli: input.cli ?? 'none',
                      credentialRef,
                      expiresAt,
                      state: 'ready',
                      createdAt: at,
                      updatedAt: at,
                      ...kept,
                    })}`
                    yield* fact({
                      aggregateType: 'connection',
                      aggregateId: id,
                      revision: 1,
                      type: 'connection.added',
                      payload: { product: input.product, webUrl, account: account.login, auth: input.auth, ...where, ...from },
                      actorId: input.actorId,
                    })
                    yield* adopt({ id, product: input.product, webUrl, accountId: account.id, workspaceKey: workspace?.key ?? null })
                  } else {
                    const revision = yield* change('connections', id, {
                      state: 'ready',
                      apiUrl,
                      auth: input.auth,
                      cli: input.cli ?? 'none',
                      accountLogin: account.login,
                      accountName: account.name,
                      expiresAt,
                      updatedAt: at,
                      ...kept,
                    })
                    yield* fact({
                      aggregateType: 'connection',
                      aggregateId: id,
                      revision,
                      type: 'connection.renewed',
                      payload: { product: input.product, auth: input.auth, ...where, ...from },
                      actorId: input.actorId,
                    })
                  }
                }),
              )
            }),
          )
          adapterCache.delete(id)
          return toInfo(yield* rowOf(id))
        })

      /**
       * Fails where a new sign-in doesn't reach a repository of the projects' on its instance that the connection it would
       * replace reaches: an organisation that refuses Althar's app keeps the token it was connected with.
       */
      /** Paths as a sentence names them: a, b and 2 more. */
      const listed = (paths: ReadonlyArray<string>) =>
        paths.length <= 3
          ? paths.length === 1
            ? (paths[0] ?? '')
            : `${paths.slice(0, -1).join(', ')} and ${paths.at(-1) ?? ''}`
          : `${paths.slice(0, 2).join(', ')} and ${paths.length - 2} more`

      const keepsReach = (
        existing: Row,
        fresh: {
          readonly product: Product
          readonly webUrl: string
          readonly apiUrl: string
          readonly credential: Credential
          readonly auth: ConnectionInfo['auth']
        },
      ) =>
        Effect.gen(function* () {
          const repositories = yield* repositoriesAt(fresh.product, fresh.webUrl)
          if (repositories.length === 0) return
          const reachIn = (report: { readonly lines: ReadonlyArray<AccessLine> }) => report.lines.find((one) => one.need === 'reach')
          const now = yield* accessOf(fresh.product, fresh.webUrl, fresh.apiUrl, fresh.credential, fresh.auth, repositories)
          if (reachIn(now)?.state === 'ok') return
          const before = yield* credential(existing.id).pipe(Effect.option)
          if (Option.isNone(before)) return
          const was = yield* accessOf(existing.product, existing.webUrl, existing.apiUrl, before.value, existing.auth, repositories)
          // Repository by repository where both checks say each; else by the whole, all reached before and not now.
          const lost =
            now.reached !== undefined && was.reached !== undefined
              ? was.reached.filter((path) => !now.reached?.includes(path))
              : reachIn(was)?.state === 'ok'
                ? repositories.map((path) => path.join('/'))
                : []
          if (lost.length === 0) return
          const reason = reachIn(now)?.reason
          const owners = new Set(lost.map((path) => (path.split('/')[0] ?? '').toLowerCase()))
          const missing = reason?.kind === 'not_installed' && owners.has(reason.owner.toLowerCase()) ? reason : null
          return yield* new WouldLoseReach({
            product: fresh.product,
            message:
              missing !== null
                ? `Althar isn’t installed on ${missing.owner}, so your connection keeps the sign-in it had. Install it there, then try again.`
                : `This sign-in can’t reach ${listed(lost)}, which your connection reaches, so it keeps the sign-in it had.`,
            install: missing?.url ?? null,
          })
        }).pipe(
          Effect.catchIf(
            (error) => !(error instanceof WouldLoseReach),
            () => Effect.void,
          ),
        )

      /*
       * Sign-ins under way, by flow id. One that ends is kept a while for its
       * window to read, then let go: a window closed meanwhile never cancels it.
       */
      const flows = new Map<string, { state: SignInState; fiber?: Fiber.Fiber<unknown, unknown>; endedAt?: number }>()
      const flowScope = yield* Effect.scope
      const sweepFlows = Effect.map(Clock.currentTimeMillis, (now) => {
        for (const [flowId, flow] of flows)
          if (flow.endedAt !== undefined && now - flow.endedAt > Duration.toMillis(FLOW_KEPT)) flows.delete(flowId)
      })

      const ended = (flowId: string, error: unknown) => {
        const flow = flows.get(flowId)
        if (flow === undefined) return
        flow.state =
          error instanceof WouldLoseReach
            ? {
                state: 'ended',
                reason: 'failed',
                message: error.message,
                ...(error.install === null ? {} : { install: error.install }),
              }
            : error instanceof SignInEnded
              ? { state: 'ended', reason: error.reason, message: error.reason === 'denied' ? 'Sign-in was declined.' : 'The code expired.' }
              : {
                  state: 'ended',
                  reason: 'failed',
                  message:
                    error instanceof ConnectorFailed
                      ? error.message
                      : error instanceof OtherAccount
                        ? `That signed in as ${error.login}, not ${error.expected}.`
                        : 'Sign-in didn’t finish.',
                }
      }

      /** Runs a sign-in to its end in the background, recording how it went. */
      const follow = (flowId: string, effect: Effect.Effect<ConnectionInfo, unknown, Store>) =>
        Effect.gen(function* () {
          const fiber = yield* Effect.forkIn(
            provide(effect).pipe(
              Effect.onExit((exit) =>
                Effect.map(Clock.currentTimeMillis, (now) => {
                  const flow = flows.get(flowId)
                  if (flow === undefined) return
                  flow.endedAt = now
                  if (exit._tag === 'Success') flow.state = { state: 'done', connectionId: exit.value.id }
                  else if (!Cause.hasInterruptsOnly(exit.cause)) ended(flowId, Option.getOrUndefined(Cause.findErrorOption(exit.cause)))
                }),
              ),
            ),
            flowScope,
          )
          yield* sweepFlows
          flows.set(flowId, { state: { state: 'waiting' }, fiber })
        })

      /**
       * Listens on the loopback address for the browser to come back with its
       * code, answering it with a page to close; listening before the address
       * is handed out, so a quick browser finds it there.
       */
      const listenForCode = (port: number, state: string, info: Pick<ProductInfo, 'product' | 'name'>) =>
        Effect.callback<
          { readonly code: Deferred.Deferred<string>; readonly port: number; readonly close: Effect.Effect<void> },
          ConnectorFailed
        >((resume) => {
          const code = Deferred.makeUnsafe<string>()
          const server: Server = createServer((req, res) => {
            const url = new URL(req.url ?? '/', `http://127.0.0.1:${port}`)
            if (url.pathname !== '/callback') return void res.writeHead(404).end()
            const given = url.searchParams.get('code')
            const ok = given !== null && url.searchParams.get('state') === state
            res.writeHead(ok ? 200 : 400, { 'content-type': 'text/html; charset=utf-8' })
            res.end(
              `<!doctype html><meta charset="utf-8"><title>Althar</title><body style="font:15px system-ui;margin:3rem">${
                ok ? `Signed in to ${info.name}. You can close this tab and go back to Althar.` : 'That sign-in didn’t come from Althar.'
              }</body>`,
            )
            if (ok) Deferred.doneUnsafe(code, Exit.succeed(given))
          })
          server.once('error', (error) =>
            resume(
              Effect.fail(
                new ConnectorFailed({ product: info.product, reason: 'unreachable', message: `Port ${port} is busy: ${error.message}` }),
              ),
            ),
          )
          // On the port asked for, or, asked for 0, any that is free: the browser comes back to whichever it is.
          server.listen(port, '127.0.0.1', () =>
            resume(Effect.succeed({ code, port: (server.address() as AddressInfo).port, close: Effect.sync(() => void server.close()) })),
          )
        })

      /** The connection a sign-in signs in again: where it is, and the account it signs in as. */
      const againOf = (connectionId: string | undefined) =>
        connectionId === undefined
          ? Effect.succeed(undefined)
          : Effect.map(rowOf(connectionId), (row) => ({
              product: row.product,
              webUrl: row.webUrl,
              sameAs: { id: row.accountId, login: row.accountLogin, workspace: workspaceOf(row) },
            }))

      const startSignIn = (given: {
        readonly product: Product
        readonly webUrl?: string
        readonly connectionId?: string
        readonly actorId: ActorId
      }) =>
        Effect.gen(function* () {
          // Signing a connection in again: at its own instance, whatever address came with it.
          const again = yield* againOf(given.connectionId)
          const input = again === undefined ? given : { ...given, product: again.product, webUrl: again.webUrl }
          const sameAs = again?.sameAs
          const info = infoOf(input.product)
          const clientId = connectors.clientIds[input.product]
          const webUrl = info === undefined ? '' : addressOf(info, input.webUrl ?? info.hosted?.webUrl ?? '')
          if (info?.browser == null || clientId === undefined || webUrl === '')
            return yield* new SignInUnavailable({ product: input.product })
          const flowId = yield* newId(Ids.command)
          if (info.browser.kind === 'device') {
            const browser = info.browser
            const authorization = yield* startDeviceFlow({
              product: input.product,
              fetch: connectors.fetch,
              codeUrl: browser.codeUrl(webUrl),
              clientId,
              ...(browser.scope === undefined ? {} : { scope: browser.scope }),
            })
            yield* follow(
              flowId,
              Effect.gen(function* () {
                const token = yield* awaitDeviceFlow({
                  product: input.product,
                  fetch: connectors.fetch,
                  tokenUrl: browser.tokenUrl(webUrl),
                  clientId,
                  authorization,
                })
                return yield* save({
                  product: input.product,
                  webUrl,
                  auth: 'device_flow',
                  cli: null,
                  secret: token,
                  actorId: input.actorId,
                  ...(sameAs === undefined ? {} : { sameAs }),
                })
              }),
            )
            return {
              flowId,
              kind: 'device',
              userCode: authorization.userCode,
              verificationUri: authorization.verificationUriComplete ?? authorization.verificationUri,
              expiresAt: authorization.expiresAt,
            } satisfies SignInStart
          }
          const browser = info.browser
          const pkce = makePkce()
          const listening = yield* listenForCode(connectors.callbackPort, pkce.state, info)
          const redirectUri = `http://127.0.0.1:${listening.port}/callback`
          yield* follow(
            flowId,
            Effect.gen(function* () {
              const code = yield* Deferred.await(listening.code).pipe(
                Effect.timeoutOrElse({
                  duration: BROWSER_WAIT,
                  orElse: () => Effect.fail(new SignInEnded({ product: input.product, reason: 'expired' })),
                }),
              )
              const token = yield* exchangeCode({
                product: input.product,
                fetch: connectors.fetch,
                tokenUrl: browser.tokenUrl,
                clientId,
                redirectUri,
                code,
                pkce,
              })
              return yield* save({
                product: input.product,
                webUrl,
                auth: 'pkce',
                cli: null,
                secret: token,
                actorId: input.actorId,
                ...(sameAs === undefined ? {} : { sameAs }),
              })
            }).pipe(Effect.ensuring(listening.close)),
          )
          return {
            flowId,
            kind: 'browser',
            url: authorizeUrl({
              authorizeUrl: browser.authorizeUrl,
              clientId,
              redirectUri,
              scope: browser.scope,
              pkce,
              extra: { prompt: 'consent' },
            }),
          } satisfies SignInStart
        })

      /* ---- connecting: where the code is, the ways in, and what a connection can do ---- */

      const hostnameOf = (url: string) => {
        try {
          return new URL(url).hostname.toLowerCase()
        } catch {
          return ''
        }
      }

      /** Each repository of every project, with its stored remotes, and where it is on this device. */
      const bindings = Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        return yield* sql<{ project: string; remotes: string; path: string | null; changeTarget: string | null }>`
          SELECT p.name AS project, b.remote_fingerprints AS remotes, l.path, b.change_target
          FROM repository_bindings b JOIN projects p ON p.id = b.project_id
          LEFT JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ${instance.deviceId}
          WHERE b.detached_at IS NULL AND p.archived_at IS NULL
          ORDER BY p.created_at, b.created_at, b.rowid`
      })

      const Remotes = Schema.fromJsonString(Schema.Array(Schema.String))

      /*
       * What answered on the servers the remotes name, by service and address: asked once a launch. The address is where a
       * web remote says, its scheme, port and the path a server may live under (`/gitlab`) included; a host's HTTPS root
       * for one over SSH, which doesn't say them.
       */
      const servers = new Map<string, { readonly product: Product; readonly webUrl: string } | null>()
      const serverAt = (service: Service, address: string) =>
        Effect.gen(function* () {
          const key = `${service} ${address}`
          if (servers.has(key)) return servers.get(key) ?? null
          const found = yield* identify(connectors.fetch, service, address)
          const known =
            found.product !== null && infoOf(found.product) !== undefined ? { product: found.product, webUrl: found.webUrl } : null
          servers.set(key, known)
          return known
        })

      /**
       * Where to ask what serves a remote: a web remote's own scheme, host and port, with its path's first folder, which a
       * server may live under and `identify` tries after the root; one over SSH, its host's HTTPS root.
       */
      const serverAddressOf = (written: string, ref: RemoteRef) => {
        if (!/^https?:\/\//i.test(written.trim())) return `https://${ref.host}`
        const web = new URL(written.trim())
        return ref.path.length > 2 ? `${web.origin}/${encodeURIComponent(ref.path[0] ?? '')}` : web.origin
      }

      /**
       * The code host that answered where a remote is, of those asked: on its host, and for a web remote its port, under the
       * path it names (`instanceAt`); null where none did, or none was asked yet.
       */
      const serverFoundAt = (written: string, ref: RemoteRef) =>
        instanceAt(
          [...servers.values()].flatMap((found) => (found !== null && infoOf(found.product)?.host === true ? [found] : [])),
          ref,
          written,
        ) ?? null

      /** The services whose code runs on a company's own servers too: each asked in turn of a host no one knows. */
      const ownCodeServices = [...new Set(connectors.products.filter((info) => info.host && info.selfHosted).map((info) => info.service))]

      /** A web address's port, empty for its scheme's own; null for a remote over SSH, whose port isn't the server's web one. */
      const webPortOf = (address: string): string | null => {
        if (!/^https?:\/\//i.test(address.trim())) return null
        try {
          return new URL(address.trim()).port
        } catch {
          return null
        }
      }

      /** An instance's own path on its host: `gitlab` for a server at tools.example.org/gitlab. */
      const basePathOf = (webUrl: string): ReadonlyArray<string> => {
        try {
          return new URL(webUrl).pathname.split('/').filter((segment) => segment !== '')
        } catch {
          return []
        }
      }

      /**
       * The instance a remote is on, of those known on its host, and on its
       * port where the remote is a web address (`written`, as reached), so two
       * servers on one host's ports are two: the one whose own path the
       * remote's starts with, the longest; else the one at the host's root, as
       * an SSH remote, which doesn't say the path, is read; else the only one
       * there. None where that leaves several.
       */
      const instanceAt = <A extends { readonly webUrl: string }>(
        known: ReadonlyArray<A>,
        ref: RemoteRef,
        written?: string,
      ): A | undefined => {
        const port = written === undefined ? null : webPortOf(written)
        const here = known.filter((at) => hostnameOf(at.webUrl) === ref.host && (port === null || webPortOf(at.webUrl) === port))
        const under = here
          .map((at) => ({ at, base: basePathOf(at.webUrl) }))
          .filter(({ base }) => base.length > 0 && base.every((segment, index) => ref.path[index]?.toLowerCase() === segment.toLowerCase()))
          .sort((a, b) => b.base.length - a.base.length)
        return under[0]?.at ?? here.find((at) => basePathOf(at.webUrl).length === 0) ?? (here.length === 1 ? here[0] : undefined)
      }

      /**
       * Where the projects' code is, by project and instance: on a hosted
       * service, a server already connected, or one connecting found. With
       * `named`, each remote is read from the repository here, for its name;
       * with a service, only its places, and each other host the remotes
       * name is asked whether it is one of that service's servers. A remote
       * is a code host's, whatever tracker shares its server; connecting a
       * tracker, its server may be where the code is.
       */
      const placesOf = (named: boolean, service?: Service) =>
        Effect.gen(function* () {
          const tracking = service !== undefined && !connectors.products.some((info) => info.service === service && info.host)
          const fits = (product: Product) => {
            const info = infoOf(product)
            return info !== undefined && (tracking ? info.service === service : info.host)
          }
          const known: Array<{ readonly product: Product; readonly webUrl: string }> = []
          for (const info of connectors.products)
            if (info.hosted !== null) known.push({ product: info.product, webUrl: info.hosted.webUrl })
          for (const row of yield* rows) known.push({ product: row.product, webUrl: row.webUrl })
          for (const found of servers.values()) if (found !== null) known.push(found)
          const read = yield* Effect.forEach(
            yield* bindings,
            (binding) =>
              Effect.gen(function* () {
                const stored = Option.getOrElse(Schema.decodeUnknownOption(Remotes)(binding.remotes), () => [] as ReadonlyArray<string>)
                const remotes =
                  named && binding.path !== null
                    ? yield* namedRemotes(binding.path).pipe(
                        Effect.map((found) => found.map((remote) => ({ name: remote.name as string | null, url: remote.url }))),
                        Effect.orElseSucceed(() => stored.map((url) => ({ name: null, url }))),
                      )
                    : stored.map((url) => ({ name: null as string | null, url }))
                // Each with its host as Althar knows it: an SSH alias of a known host is that host.
                const knows = (host: string) => known.some((at) => hostnameOf(at.webUrl) === host)
                const reachedUrls = yield* Effect.forEach(remotes, (remote) =>
                  Effect.map(reachedRemote(remote.url, knows), (url) => ({ name: remote.name, url })),
                )
                // Where its work is pushed: origin (a fork's own), else its first remote; and where the project sends branches to the
                // repository it was forked from, that one too, as publishing does.
                const origin = reachedUrls.find((remote) => remote.name === 'origin') ?? reachedUrls[0]
                const fork =
                  binding.changeTarget === 'upstream_branch'
                    ? forkOf(remotes.flatMap((r) => (r.name === null ? [] : [{ name: r.name, url: r.url }])))
                    : null
                const upstream = fork === null ? undefined : reachedUrls.find((remote) => remote.name === fork.upstream.remote)
                const pushes = [origin, upstream].flatMap((remote) => (remote === undefined ? [] : [remote.url]))
                return { project: binding.project, path: binding.path, remotes: reachedUrls, pushes }
              }),
            { concurrency: 4 },
          )
          // The servers no product is known on, asked what they are, a few at a time: each where its remote says it is.
          if (service !== undefined) {
            const unknown = new Set<string>()
            const coding = known.filter((at) => infoOf(at.product)?.host === true)
            for (const binding of read)
              for (const remote of binding.remotes) {
                const ref = parseRemote(remote.url)
                if (ref !== null && instanceAt(coding, ref, remote.url) === undefined && ref.host.includes('.'))
                  unknown.add(serverAddressOf(remote.url, ref))
              }
            yield* Effect.forEach(
              [...unknown],
              (address) =>
                Effect.map(serverAt(service, address), (found) => {
                  if (found !== null) known.push(found)
                }),
              { concurrency: 4 },
            )
          }
          const candidates = [...new Map(known.filter((at) => fits(at.product)).map((at) => [`${at.product} ${at.webUrl}`, at])).values()]
          const places = new Map<
            string,
            { place: Place & { repositories: Array<string> }; paths: Array<string>; pushes: Array<ReadonlyArray<string>> }
          >()
          for (const binding of read)
            for (const remote of binding.remotes) {
              const ref = parseRemote(remote.url)
              const at = ref === null ? undefined : instanceAt(candidates, ref, remote.url)
              if (ref === null || at === undefined) continue
              if (service !== undefined && infoOf(at.product)?.service !== service) continue
              const key = `${binding.project} ${at.product} ${at.webUrl}`
              const entry = places.get(key) ?? {
                place: { product: at.product, webUrl: at.webUrl, project: binding.project, remote: remote.name, repositories: [] },
                paths: [],
                pushes: [],
              }
              // The repository's path as its code host knows it: under the instance's own path, as its page reads it.
              const page = pageOf(at.product, at.webUrl, ref.path).path
              const path = page.join('/')
              if (!entry.place.repositories.includes(path)) entry.place.repositories.push(path)
              if (binding.pushes.includes(remote.url) && !entry.pushes.some((one) => one.join('/') === path)) entry.pushes.push(page)
              if (binding.path !== null && !entry.paths.includes(binding.path)) entry.paths.push(binding.path)
              places.set(key, entry)
            }
          return [...places.values()]
        })

      /** The token's name on a service's page: Althar, for the one project it is for, and the day, since GitHub wants each name once. */
      const tokenName = (projects: ReadonlyArray<string>, today: string) => {
        const [only] = projects
        const day = ` (${today})`
        return projects.length === 1 && only !== undefined ? `Althar for ${only.slice(0, 40 - 11 - day.length)}${day}` : `Althar${day}`
      }

      /** Where a token is made on an instance, filled in for its places: the projects it is for, and their repositories' one owner. */
      const tokenPageOf = (product: Product, webUrl: string, places: ReadonlyArray<Place>, today: string) => {
        const info = infoOf(product)
        if (info === undefined) return null
        const here = places.filter((place) => place.product === product && place.webUrl === webUrl)
        const owners = [...new Set(here.flatMap((place) => place.repositories.map((path) => path.split('/')[0] ?? '')))]
        const [owner] = owners
        return info.token.page(webUrl, {
          name: tokenName([...new Set(here.map((place) => place.project))], today),
          ...(owners.length === 1 && owner !== undefined && owner !== '' ? { owner } : {}),
        })
      }

      /** The product's check, as a token or an app's sign-in it is given would be asked. */
      const accessOf = (
        product: Product,
        webUrl: string,
        apiUrl: string,
        credential: Credential,
        auth: ConnectionInfo['auth'],
        repositories: ReadonlyArray<ReadonlyArray<string>>,
        pushes?: ReadonlyArray<ReadonlyArray<string>>,
        scopes?: ReadonlyArray<string> | null,
      ) =>
        Effect.gen(function* () {
          const info = infoOf(product)
          const access = info?.access
          if (info === undefined || access == null) {
            // Without a check of its own, the product says who it signs in as, and no more.
            const made = info?.make?.({ fetch: connectors.fetch, apiUrl, webUrl, credential: Effect.succeed(credential) })
            const account = yield* ((made?.host ?? made?.tracker)?.account ?? Effect.fail(null)).pipe(Effect.option)
            return {
              account: Option.getOrNull(account),
              lines: [
                {
                  need: 'account' as const,
                  state: Option.isSome(account) ? ('ok' as const) : ('no' as const),
                  fact: Option.match(account, { onNone: () => null, onSome: (found) => found.login }),
                  count: null,
                  reason: Option.isSome(account) ? null : { kind: 'refused' as const },
                },
              ],
              expiresAt: null,
              scopes: null,
            }
          }
          return yield* access({
            fetch: connectors.fetch,
            apiUrl,
            webUrl,
            hosted: info.hosted !== null && hostnameOf(info.hosted.webUrl) === hostnameOf(webUrl),
            credential,
            auth,
            repositories,
            ...(pushes === undefined ? {} : { pushes }),
            ...(scopes === undefined ? {} : { scopes }),
            ...(connectors.appSlug === undefined ? {} : { appSlug: connectors.appSlug }),
          })
        })

      /**
       * Where gh's or glab's sign-in may go, as the instance's own address:
       * over HTTPS only, to the hosted service at its own address however it
       * was written, or to a server connected or found where a project's
       * remote names it. Null anywhere else, before the tool is asked for
       * its token.
       */
      const cliDestination = (product: Product, typed: string) =>
        Effect.gen(function* () {
          const info = infoOf(product)
          if (info === undefined) return null
          let url: URL
          try {
            url = new URL(typed)
          } catch {
            return null
          }
          if (url.protocol !== 'https:' || url.username !== '' || url.password !== '' || url.search !== '' || url.hash !== '') return null
          const hosted = info.hosted?.webUrl
          if (hosted !== undefined && url.hostname === hostnameOf(hosted))
            return url.origin === new URL(hosted).origin && url.pathname.replace(/\/+$/, '') === '' ? hosted : null
          const webUrl = addressOf(info, typed)
          const connected = (yield* rows).some((row) => row.product === product && row.webUrl === webUrl)
          const found = [...servers.values()].some((server) => server?.product === product && server.webUrl === webUrl)
          return connected || found ? webUrl : null
        })

      /** gh's or glab's sign-in to an instance here, and who it is: null where the tool isn't signed in there, or its token no longer works. */
      const cliSignIn = (tool: CliTool, product: Product, instanceUrl: string) =>
        Effect.gen(function* () {
          const info = infoOf(product)
          const webUrl = yield* cliDestination(product, instanceUrl)
          if (webUrl === null) return null
          const token = yield* connectors.cliToken(tool, hostnameOf(webUrl))
          if (info === undefined || token === null) return null
          const report = yield* accessOf(product, webUrl, info.apiFor(webUrl), { kind: 'bearer', token }, 'token', [])
          return report.account === null
            ? null
            : { product, webUrl, tool, account: report.account.login, scopes: report.scopes === null ? null : [...report.scopes] }
        })

      /** The command line of a service's code host, whose sign-in a connection can take: gh's, glab's. */
      const toolOf = (service: Service): CliTool | null =>
        Object.values(products).find((info) => info.service === service && info.hosting?.cli != null)?.hosting?.cli?.tool ?? null

      /** The email the projects commit with: a place's repository's git config, else git's own. */
      const emailOf = (paths: ReadonlyArray<{ readonly project: string; readonly path: string }>) =>
        Effect.gen(function* () {
          for (const { project, path } of paths) {
            const address = yield* git(path, 'config', 'user.email').pipe(Effect.orElseSucceed(() => ''))
            if (address.includes('@')) return { address, project }
          }
          const address = yield* git(homedir(), 'config', '--global', 'user.email').pipe(Effect.orElseSucceed(() => ''))
          return address.includes('@') ? { address, project: null } : null
        })

      const today = Effect.map(Clock.currentTimeMillis, (now) => new Date(now).toISOString().slice(0, 10))

      const guide = (service: Service) =>
        Effect.gen(function* () {
          const found = yield* placesOf(true, service)
          const places = found.map((entry) => entry.place)
          const instances = new Map<string, { readonly product: Product; readonly webUrl: string }>()
          for (const info of connectors.products)
            if (info.service === service && info.hosted !== null)
              instances.set(`${info.product} ${info.hosted.webUrl}`, { product: info.product, webUrl: info.hosted.webUrl })
          for (const place of places) instances.set(`${place.product} ${place.webUrl}`, { product: place.product, webUrl: place.webUrl })
          // Each connection's own instance too, for its token to be made again there.
          for (const row of yield* rows)
            if (infoOf(row.product)?.service === service)
              instances.set(`${row.product} ${row.webUrl}`, { product: row.product, webUrl: row.webUrl })
          const tool = toolOf(service)
          const clis =
            tool === null
              ? []
              : (yield* Effect.forEach(
                  [...instances.values()],
                  // One instance whose CLI didn't answer offers no sign-in of its own; the others still do.
                  ({ product, webUrl }) =>
                    cliSignIn(tool, product, webUrl).pipe(
                      Effect.catchTag('CliUnanswered', () => Effect.succeed(null)),
                      contained('GetConnectGuide.cli', () => null),
                    ),
                  { concurrency: 2 },
                )).filter((cli) => cli !== null)
          // Bitbucket Cloud and Jira Cloud take the Atlassian account's email with a token.
          const wantsEmail = connectors.products.some((info) => info.service === service && info.token.needs === 'email')
          const email = wantsEmail
            ? yield* emailOf(
                found.length > 0
                  ? found.flatMap((entry) => entry.paths.map((path) => ({ project: entry.place.project, path })))
                  : (yield* bindings).flatMap((binding) =>
                      binding.path === null ? [] : [{ project: binding.project, path: binding.path }],
                    ),
              )
            : null
          const day = yield* today
          const tokenPages = [...instances.values()].flatMap(({ product, webUrl }) => {
            const url = tokenPageOf(product, webUrl, places, day)
            return url === null ? [] : [{ product, webUrl, url }]
          })
          return { service, places, clis, email, tokenPages } satisfies Guide
        })

      const findServer = (service: Service, typed: string) =>
        Effect.gen(function* () {
          const found = yield* identify(connectors.fetch, service, typed)
          // A product this runtime has no adapter for is something else, as far as connecting goes.
          const product = found.product !== null && infoOf(found.product) !== undefined ? found.product : null
          const places = (yield* placesOf(false, service)).map((entry) => entry.place)
          return {
            product,
            webUrl: found.webUrl,
            reason: product === null ? (found.reason ?? 'other') : null,
            tokenPage: product === null ? null : tokenPageOf(product, found.webUrl, places, yield* today),
          } satisfies Found
        })

      /**
       * Keeps the workspace a connection's sign-in reaches, where it said one
       * Althar didn't keep: one made before Althar kept workspaces, or one
       * renamed since. Nothing else of it changes.
       */
      const learnWorkspace = (row: Row, workspace: Workspace) =>
        Effect.gen(function* () {
          if (row.workspaceKey === workspace.key && row.workspaceName === workspace.name) return
          const sql = yield* SqlClient.SqlClient
          yield* sql.withTransaction(
            Effect.gen(function* () {
              const revision = yield* change('connections', row.id, { workspaceKey: workspace.key, workspaceName: workspace.name })
              yield* fact({
                aggregateType: 'connection',
                aggregateId: row.id,
                revision,
                type: 'connection.workspace_learned',
                payload: { product: row.product, workspace: workspace.key },
                actorId: instance.systemId,
              })
            }),
          )
        })

      /**
       * What a connection's predecessors held: the issues, drafts and reviews
       * of one removed on this computer, of the same product on the same
       * server, as the same account, or in the same workspace where both
       * know theirs. Removed and made again, as signing in anew does, a
       * connection is a new one, and they go on through it rather than
       * through one that is gone. Another account or workspace takes none.
       */
      const adopt = (row: Pick<Row, 'id' | 'product' | 'webUrl' | 'accountId' | 'workspaceKey'>) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const before = sql`
            SELECT was.id FROM connections was
            WHERE was.device_id = ${instance.deviceId} AND was.product = ${row.product} AND was.web_url = ${row.webUrl}
              AND was.state = 'removed' AND was.id <> ${row.id}
              AND CASE WHEN was.workspace_key IS NULL OR ${row.workspaceKey} IS NULL THEN was.account_id = ${row.accountId}
                ELSE was.workspace_key = ${row.workspaceKey} END`
          for (const [table, aggregateType] of [
            ['external_links', 'external_link'],
            ['issue_drafts', 'issue_draft'],
            ['review_drafts', 'review_draft'],
          ] as const) {
            const held = yield* sql<{ id: string; projectId: ProjectId; was: string }>`
              SELECT id, project_id, connection_id AS was FROM ${sql(table)} WHERE connection_id IN (${before})`
            for (const one of held) {
              const revision = yield* change(table, one.id, { connectionId: row.id })
              yield* fact({
                projectId: one.projectId,
                aggregateType,
                aggregateId: one.id,
                revision,
                type: `${aggregateType}.connection_moved`,
                payload: { from: one.was, to: row.id },
                actorId: instance.systemId,
              })
            }
          }
        })

      /** Each connection takes what its predecessors left, as one made again by an Althar before this one didn't: once a launch. */
      const adoptAll = Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        for (const row of (yield* rows).toReversed()) yield* sql.withTransaction(adopt(row))
      })

      /** Each ready connection whose product reaches one workspace a sign-in, and that doesn't know its own yet, asks it: once a launch. */
      const learnWorkspaces = Effect.gen(function* () {
        for (const row of yield* rows) {
          if (row.state !== 'ready' || row.workspaceKey !== null || infoOf(row.product)?.workspaces !== true) continue
          const account = adaptersOf(row).tracker?.account
          if (account === undefined) continue
          yield* Effect.flatMap(account, (said) => (said.workspace === undefined ? Effect.void : learnWorkspace(row, said.workspace))).pipe(
            Effect.catchCause((cause) => Effect.logDebug('A connection didn’t say its workspace', cause)),
          )
        }
      })

      /** The projects' repositories on an instance, each once. */
      const repositoriesAt = (product: Product, webUrl: string) =>
        Effect.map(placesOf(false), (found) => {
          const repositories = found
            .map((entry) => entry.place)
            .filter((place) => place.product === product && place.webUrl === webUrl)
            .flatMap((place) => place.repositories.map((path) => path.split('/')))
          return [...new Map(repositories.map((path) => [path.join('/'), path])).values()]
        })

      const pushCause = (connectionId: string, path: ReadonlyArray<string>) =>
        Effect.gen(function* () {
          const row = yield* rowOf(connectionId)
          const now = yield* credential(connectionId)
          const report = yield* accessOf(row.product, row.webUrl, row.apiUrl, now, row.auth, [path], [path])
          const said = report.lines
            .find((line) => line.need === 'push')
            ?.repositories?.find((one) => one.path.toLowerCase() === path.join('/').toLowerCase())
          // A role, where the host said the account may only read; the sign-in, where it said the account may push and git
          // still refused it; anything else isn't established.
          if (said?.reason?.kind === 'role' && said.accountPush === false) return 'role' as const
          if (said?.reason?.kind === 'no_push' && said.accountPush === true) return 'token' as const
          return null
        })

      const check = (connectionId: string, project?: string) =>
        Effect.gen(function* () {
          const row = yield* rowOf(connectionId)
          const info = infoOf(row.product)
          // The credential and what is said of it, from the one token set, renewed first where it is about to run out.
          const { credential: now, kept } = yield* current(connectionId).pipe(Effect.mapError(refusedFor(row)))
          // Its remotes by name, as git has them: which of them a project's work is pushed to, and which it only reads.
          const here = (yield* placesOf(true)).filter(
            (entry) =>
              entry.place.product === row.product &&
              entry.place.webUrl === row.webUrl &&
              (project === undefined || entry.place.project === project),
          )
          const repositories = here.flatMap((entry) => entry.place.repositories.map((path) => path.split('/')))
          const unique = [...new Map(repositories.map((path) => [path.join('/'), path])).values()]
          const pushes = [...new Map(here.flatMap((entry) => entry.pushes).map((path) => [path.join('/'), path])).values()]
          const report = yield* accessOf(row.product, row.webUrl, row.apiUrl, now, row.auth, unique, pushes, scopesOf(kept))
          if (report.account?.workspace !== undefined && report.account.id === row.accountId)
            yield* learnWorkspace(row, report.account.workspace)
          return {
            connectionId,
            lines: report.lines,
            expiresAt: report.expiresAt ?? (kept.kind === 'oauth' ? kept.expiresAt : null),
            renews: kept.kind === 'oauth' && kept.refreshToken !== null,
            settings: info?.token.settings(row.webUrl) ?? row.webUrl,
          } satisfies Check
        })

      const connectCli = (input: {
        readonly product: Product
        readonly webUrl: string
        readonly connectionId?: string
        readonly actorId: ActorId
      }) =>
        Effect.gen(function* () {
          // Signing a connection in again: at its own instance, whatever address came with it.
          const again = yield* againOf(input.connectionId)
          const product = again?.product ?? input.product
          const info = infoOf(product)
          const tool = info === undefined ? null : toolOf(info.service)
          if (tool === null) return yield* new CliSignedOut({ tool: 'gh', host: hostnameOf(input.webUrl) })
          // The address is checked before the tool is asked: its token goes nowhere else.
          const address = again?.webUrl ?? input.webUrl
          const webUrl = yield* cliDestination(product, address)
          if (webUrl === null) return yield* new CliElsewhere({ tool, address })
          const host = hostnameOf(webUrl)
          const token = yield* connectors.cliToken(tool, host)
          if (token === null) return yield* new CliSignedOut({ tool, host })
          return yield* save({
            product,
            webUrl,
            auth: 'token',
            cli: tool,
            secret: { token, user: null, key: null },
            actorId: input.actorId,
            ...(again === undefined ? {} : { sameAs: again.sameAs }),
          })
        })

      const connectToken = (input: {
        readonly product: Product
        readonly webUrl?: string
        readonly user?: string
        readonly key?: string
        readonly token: string
        readonly connectionId?: string
        readonly actorId: ActorId
      }) =>
        Effect.gen(function* () {
          const token = input.token.trim()
          if (input.connectionId === undefined)
            return yield* save({
              product: input.product,
              webUrl: input.webUrl ?? infoOf(input.product)?.hosted?.webUrl ?? '',
              auth: 'token',
              cli: null,
              secret: { token, user: input.user?.trim() ?? null, key: input.key?.trim() ?? null },
              actorId: input.actorId,
            })
          // Signing a connection in again: its address, and the email or key that went with its token, stay as they were.
          const row = yield* rowOf(input.connectionId)
          const kept = yield* stored(row).pipe(Effect.option)
          const was = Option.getOrUndefined(kept)
          return yield* save({
            product: row.product,
            webUrl: row.webUrl,
            auth: 'token',
            cli: null,
            secret: {
              token,
              user: input.user?.trim() ?? (was?.kind === 'token' ? was.user : null),
              key: input.key?.trim() ?? (was?.kind === 'token' ? (was.key ?? null) : null),
            },
            actorId: input.actorId,
            sameAs: { id: row.accountId, login: row.accountLogin, workspace: workspaceOf(row) },
          })
        })

      /**
       * The hosts a connection's links are on: its address's, and a Jira Cloud
       * site's atlassian.net one too where it lives on its own domain, since
       * its links are on either.
       */
      const linkHostsOf = (row: Pick<Row, 'product' | 'webUrl' | 'apiUrl'>): ReadonlyArray<string> =>
        [...new Set([hostnameOf(row.webUrl), ...(row.product === 'jira_cloud' ? [hostnameOf(row.apiUrl)] : [])])].filter(
          (host) => host !== '',
        )

      const knownHosts = Effect.map(rows, (all): KnownHosts => {
        const hosts = new Map(hostedOf(connectors.products))
        for (const row of all) for (const host of linkHostsOf(row)) hosts.set(host, row.product)
        return hosts
      })

      /** A remote with its host as Althar knows it: as written where it knows that host, else where ssh's config takes it. */
      const reached = (remote: string) =>
        Effect.gen(function* () {
          const known = yield* knownHosts
          return yield* reachedRemote(remote, (host) => known.has(host))
        })

      /**
       * A connection's code host, where the remote is on its instance (`instanceAt`, of those of its state on the host), with
       * the repository's path there: under the instance's own path, as its API reads it (`team/api` for a remote at
       * host/gitlab/team/api on a server at host/gitlab).
       */
      const hostAt = (
        candidates: ReadonlyArray<Row>,
        ref: RemoteRef & { readonly written: string },
      ): { readonly row: Row; readonly host: CodeHost; readonly path: ReadonlyArray<string> } | undefined => {
        const row = instanceAt(
          candidates.filter((one) => adaptersOf(one).host !== undefined),
          ref,
          ref.written,
        )
        const host = row === undefined ? undefined : adaptersOf(row).host
        return row === undefined || host === undefined ? undefined : { row, host, path: pageOf(row.product, row.webUrl, ref.path).path }
      }

      const hostOf = (remotes: ReadonlyArray<string>, options: { readonly fromCli?: boolean } = {}) =>
        Effect.gen(function* () {
          const all = yield* rows
          const refs = (yield* Effect.forEach(remotes, reached)).flatMap((written, at) => {
            const ref = parseRemote(written)
            return ref === null ? [] : [{ ...ref, written, remote: remotes[at] ?? written }]
          })
          const ready = all.filter((row) => row.state === 'ready')
          for (const ref of refs) {
            const at = hostAt(ready, ref)
            if (at !== undefined) return { connectionId: at.row.id, host: at.host, path: at.path, remote: ref.remote }
          }
          // None ready there: one that needs signing in again, made with gh's or glab's sign-in, takes the tool's again where it can.
          if (options.fromCli === true)
            for (const ref of refs) {
              const again = hostAt(
                all.filter((row) => row.state === 'reauth_required'),
                ref,
              )
              if (again === undefined) continue
              yield* fromCli(again.row).pipe(Effect.orElseSucceed(() => null))
              // Ready now: its tool's sign-in took over, or another call's did meanwhile.
              const now = yield* rowOf(again.row.id).pipe(Effect.orElseSucceed(() => null))
              const at = now?.state === 'ready' ? hostAt([now], ref) : undefined
              if (at !== undefined) return { connectionId: at.row.id, host: at.host, path: at.path, remote: ref.remote }
            }
          return null
        })

      const placeOf = (remote: string) =>
        Effect.gen(function* () {
          const written = yield* reached(remote)
          const ref = parseRemote(written)
          if (ref === null) return null
          // The connections on the instance the remote is on: on its host, and its port and the path it names.
          const coding = (yield* rows).filter((row) => infoOf(row.product)?.host === true)
          const instance = instanceAt(coding, ref, written)
          const here = instance === undefined ? [] : coding.filter((row) => row.webUrl === instance.webUrl)
          const row = here.find((candidate) => candidate.state === 'ready') ?? here[0]
          const hostedThere = hostedOf(connectors.products).get(ref.host)
          // No one connected there, and no hosted service: a company's own server, where asking it found one.
          const found = row === undefined && hostedThere === undefined ? serverFoundAt(written, ref) : null
          const product = row?.product ?? hostedThere ?? found?.product
          const info = product === undefined ? undefined : infoOf(product)
          const connection = row === undefined ? null : toInfo(row)
          if (info === undefined || !info.host)
            return { host: ref.host, path: ref.path, code: null, url: null, connection } satisfies RemotePlace
          const hosted = info.hosted !== null && hostnameOf(info.hosted.webUrl) === ref.host
          const page = pageOf(
            info.product,
            connection?.webUrl ?? (hosted ? info.hosted?.webUrl : undefined) ?? found?.webUrl ?? `https://${ref.host}`,
            ref.path,
          )
          return {
            host: ref.host,
            path: page.path,
            code: { product: info.product, name: info.name, hosted },
            url: page.url,
            connection,
            ...(found === null ? {} : { server: found.webUrl }),
          } satisfies RemotePlace
        })

      const learnServers = (remotes: ReadonlyArray<string>) =>
        Effect.gen(function* () {
          const hosted = hostedOf(connectors.products)
          const coding = (yield* rows).filter((row) => infoOf(row.product)?.host === true)
          let learned = false
          for (const remote of remotes) {
            const written = yield* reached(remote)
            const ref = parseRemote(written)
            // A folder, a name with no domain (a host in ssh's config), a hosted service's, or a server Althar knows a code
            // host on already: connected or found there, on its port and the path it names, so another on the same host is asked.
            if (
              ref === null ||
              !ref.host.includes('.') ||
              hosted.has(ref.host) ||
              instanceAt(coding, ref, written) !== undefined ||
              serverFoundAt(written, ref) !== null
            )
              continue
            const address = serverAddressOf(written, ref)
            for (const service of ownCodeServices) {
              const asked = servers.has(`${service} ${address}`)
              const found = yield* serverAt(service, address)
              if (found === null || infoOf(found.product)?.host !== true) continue
              learned ||= !asked
              break
            }
          }
          return learned
        })

      const resolve = (link: string) =>
        Effect.gen(function* () {
          const ref = parseLink(link, yield* knownHosts)
          if (ref === null) return null
          const there = (yield* rows).filter(
            (candidate) => candidate.state === 'ready' && candidate.product === ref.product && linkHostsOf(candidate).includes(ref.host),
          )
          // A link that names its workspace goes to the connection in it, else to one that doesn't know its own yet, never to
          // another workspace's, where the same key is another issue; one that names none, to any.
          const workspace = ref.kind === 'issue' ? ref.workspace : undefined
          const row =
            workspace === undefined
              ? there[0]
              : (there.find((candidate) => candidate.workspaceKey?.toLowerCase() === workspace) ??
                there.find((candidate) => candidate.workspaceKey === null))
          return row === undefined ? null : { connectionId: row.id, ref, ...adaptersOf(row) }
        })

      yield* provide(adoptAll).pipe(
        Effect.catchCause((cause) => Effect.logWarning('Connections made again didn’t take over what they held', cause)),
      )
      yield* Effect.forkIn(provide(afterOpen(startup('connection-workspaces', learnWorkspaces))), scope)

      return Connections.of({
        list: provide(Effect.map(rows, (all) => all.map(toInfo))),
        products: connectors.products.map((info) => ({
          ...info,
          browserSignIn: info.browser !== null && connectors.clientIds[info.product] !== undefined,
        })),
        startSignIn: (input) => provide(startSignIn(input)),
        signIn: (flowId) => {
          const flow = flows.get(flowId)
          return flow === undefined ? Effect.fail(new NotFound({ kind: 'sign-in', id: flowId })) : Effect.succeed(flow.state)
        },
        cancelSignIn: (flowId) =>
          Effect.gen(function* () {
            const flow = flows.get(flowId)
            if (flow?.fiber !== undefined) yield* Fiber.interrupt(flow.fiber)
            flows.delete(flowId)
          }),
        connectToken: (input) => provide(connectToken(input)),
        connectCli: (input) => provide(connectCli(input)),
        places: provide(Effect.map(placesOf(false), (found) => found.map((entry) => entry.place))),
        guide: (service) => provide(guide(service)),
        findServer: (service, typed) => provide(findServer(service, typed)),
        check: (connectionId, project) => provide(check(connectionId, project)),
        pushCause: (connectionId, path) => provide(pushCause(connectionId, path)).pipe(Effect.orElseSucceed(() => null)),
        remove: (connectionId, actorId) =>
          provide(
            Effect.uninterruptibleMask((restore) => {
              removing.set(connectionId, (removing.get(connectionId) ?? 0) + 1)
              return restore(
                sharesOf(connectionId).withPermits(ALL_SHARES)(
                  writeLock(connectionId).withPermits(1)(
                    Effect.gen(function* () {
                      const row = yield* rowOf(connectionId)
                      yield* moveTo(row, 'removed', 'connection.removed', actorId)
                      yield* secrets.remove(row.credentialRef)
                      adapterCache.delete(connectionId)
                    }),
                  ),
                ),
              ).pipe(
                Effect.onExit((exit) =>
                  Effect.sync(() => {
                    const left = (removing.get(connectionId) ?? 1) - 1
                    if (left > 0) removing.set(connectionId, left)
                    else removing.delete(connectionId)
                    // Its shares are let go only once it is removed: each taken after reads so in its row. A removal stopped or
                    // failed keeps them, as what holds one still may, and the next removal waits for it.
                    if (Exit.isSuccess(exit)) shares.delete(connectionId)
                  }),
                ),
              )
            }),
          ),
        whileThere: (connectionId, effect) =>
          sharesOf(connectionId).withPermits(1)(
            Effect.gen(function* () {
              // Taken after its removal began, or after it ended, the share reads nothing: checked once held, so none slips past.
              if (removing.has(connectionId)) return Option.none()
              const there = yield* provide(
                Effect.gen(function* () {
                  const sql = yield* SqlClient.SqlClient
                  const [row] = yield* sql<{ id: string }>`SELECT id FROM connections WHERE id = ${connectionId} AND state <> 'removed'`
                  return row !== undefined
                }),
              )
              return there ? Option.some(yield* effect) : Option.none()
            }),
          ),
        adapters: (connectionId) => provide(Effect.map(rowOf(connectionId), (row) => ({ ...adaptersOf(row), info: toInfo(row) }))),
        hostOf: (remotes, options) => provide(hostOf(remotes, options)),
        placeOf: (remote) => provide(placeOf(remote)),
        learnServers: (remotes) => provide(learnServers(remotes)),
        reached: (remote) => provide(reached(remote)),
        resolve: (link) => provide(resolve(link)),
        trackers: provide(
          Effect.map(rows, (all) =>
            all.flatMap((row) => {
              const tracker = row.state === 'ready' ? adaptersOf(row).tracker : undefined
              return tracker === undefined ? [] : [{ connectionId: row.id, product: row.product, workspace: workspaceOf(row), tracker }]
            }),
          ),
        ),
      })
    }),
  )
}

/**
 * Althar's own way to a remote of a clone, signed in, where a connection reaches its host: null where none does, or
 * where Althar has no connections. The coordinator's copies are fetched by it where the person's git can't reach the
 * host (DEV-324).
 */
export const signedRemote = (connections: Option.Option<Connections['Service']>) => (repository: string, remote: string) =>
  Effect.gen(function* () {
    if (Option.isNone(connections)) return null
    const url = (yield* namedRemotes(repository).pipe(Effect.orElseSucceed(() => []))).find((one) => one.name === remote)?.url
    const found = url === undefined ? null : yield* connections.value.hostOf([url])
    if (found === null) return null
    return yield* found.host.pushTarget(yield* found.host.repository(found.path))
  })
