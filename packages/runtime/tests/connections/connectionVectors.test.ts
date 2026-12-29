import { vectors } from '@althar/testing/vectors'
import { type Fetch, products } from '@althar/connectors'
import { afterAll, describe, it } from '@effect/vitest'
import { Effect, Exit, Cause, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'

import { Connections } from '../../src/connections/connections'
import { Secrets, SecretsUnavailable } from '../../src/connections/secrets'
import { CliUnanswered } from '../../src/kit/errors/errors'
import { Connectors } from '../../src/store/instance/config'
import { DEVICE, type Ground, overGround, PERSON } from '../support/agentVectors'

/*
 * Connections, step by step, for the Rust to do the same (apps/runtime/crates/place/tests/agents/connections.rs): every
 * product's own adapter and check over a network the case answers for, gh and glab as the case says, and the keychain read
 * whole. What each step asked of the network is said with what came of it, in the order of its lines rather than of its
 * asking, as calls made together have none.
 */

const { vector, kept } = vectors(new URL('../../../../apps/runtime/crates/place/tests/vectors/connections.json', import.meta.url))

interface Answer {
  readonly status?: number
  readonly json?: unknown
  readonly headers?: Readonly<Record<string, string>>
}
interface Route {
  /** The method and the address. */
  readonly on: string
  /** Only for a call signed in with this. */
  readonly token?: string
  /** What it answers, in turn; the last from there on. */
  readonly says: ReadonlyArray<Answer>
}
/** What a tool says when asked for a host, in turn; the last from there on: `null` for no sign-in, `false` where it didn't answer. */
type Clis = Readonly<Record<string, ReadonlyArray<string | null | false>>>

type Step =
  | { readonly do: 'routes'; readonly routes: ReadonlyArray<Route> }
  | { readonly do: 'clis'; readonly clis: Clis }
  | {
      readonly do: 'token'
      readonly product: string
      readonly token: string
      readonly webUrl?: string
      readonly user?: string
      readonly key?: string
      /** A connection, by its place among those made. */
      readonly again?: number
    }
  | { readonly do: 'cli'; readonly product: string; readonly webUrl: string; readonly again?: number }
  | { readonly do: 'sign in'; readonly product: string; readonly webUrl?: string; readonly again?: number }
  /** How a sign-in goes, by its place among those begun: as it is, or once it isn't waiting any more. */
  | { readonly do: 'flow'; readonly flow: number; readonly ended?: boolean }
  | { readonly do: 'cancel'; readonly flow: number }
  | { readonly do: 'advance'; readonly ms: number }
  | { readonly do: 'check'; readonly connection: number; readonly project?: string }
  | { readonly do: 'push cause'; readonly connection: number; readonly path: ReadonlyArray<string> }
  /** Who a connection's adapter signs in as, watched. */
  | { readonly do: 'account'; readonly connection: number }
  | { readonly do: 'remove'; readonly connection: number }
  | { readonly do: 'while there'; readonly connection: number }
  | { readonly do: 'guide' | 'find'; readonly service: string; readonly typed?: string }
  | { readonly do: 'list' | 'places' | 'trackers' }
  | { readonly do: 'host of'; readonly remotes: ReadonlyArray<string>; readonly fromCli?: boolean }
  | { readonly do: 'place of' | 'resolve'; readonly of: string }
  | { readonly do: 'keychain'; readonly away?: string; readonly lose?: number; readonly keep?: readonly [number, string] }
  | { readonly do: 'sql'; readonly sql: string }
  | { readonly do: 'together'; readonly steps: ReadonlyArray<Step> }

interface Case extends Ground {
  readonly clientIds?: Readonly<Record<string, string>>
  readonly appSlug?: string
  readonly routes?: ReadonlyArray<Route>
  readonly clis?: Clis
  /** What the keychain has as the runtime starts, by its name. */
  readonly keychain?: Readonly<Record<string, string>>
}

/** What failed, as the case says it: its kind, and the fields a window or an agent is told. */
const failure = (error: unknown) => {
  const { _tag, reason, message, status, login, expected, install, tool, host, address, product, kind } = error as Record<string, unknown>
  switch (_tag) {
    case 'ConnectorFailed':
      return { failed: reason, message, status: status ?? null }
    case 'SecretsUnavailable':
      return { secrets: reason }
    case 'OtherAccount':
      return { login, expected }
    case 'WouldLoseReach':
      return { message, install }
    case 'CliSignedOut':
      return { signedOut: tool, host }
    case 'CliElsewhere':
      return { elsewhere: tool, address }
    case 'NotConnected':
      return { notConnected: product }
    case 'SignInUnavailable':
      return { unavailable: product }
    case 'NotFound':
      return { notFound: kind }
    case 'NoToken':
      return { noToken: message }
    default:
      return { error: _tag, words: String(error) }
  }
}

/** Lets what is under way get as far as it can without the clock: the network's answers are promises. */
const settle = Effect.promise(async () => {
  for (let turn = 0; turn < 40; turn++) await new Promise((resolve) => setImmediate(resolve))
})

const case_ = (name: string, given: Case, steps: ReadonlyArray<Step>) =>
  it.effect(name, () =>
    Effect.gen(function* () {
      const output = yield* overGround(given, (folder) => {
        const world = { routes: given.routes ?? [], clis: given.clis ?? {}, away: undefined as string | undefined }
        const said = new Map<unknown, number>()
        const next = <A>(list: ReadonlyArray<A>): A => {
          const at = said.get(list) ?? 0
          said.set(list, at + 1)
          return list[Math.min(at, list.length - 1)] as A
        }
        let sent: Array<string> = []
        const fetch: Fetch = async (url, init = {}) => {
          const headers = (init.headers ?? {}) as Record<string, string>
          const signed = headers.authorization ?? headers['private-token'] ?? ''
          const method = init.method ?? 'GET'
          const body = typeof init.body === 'string' ? ` ${init.body}` : ''
          sent.push(`${method} ${url}${signed === '' ? '' : ` as ${signed}`}${body}`)
          const token = signed.replace(/^\S+ /, '')
          const route = world.routes.find((one) => one.on === `${method} ${url}` && (one.token === undefined || one.token === token))
          const answer = route === undefined ? { status: 404, json: { message: 'Not Found' } } : next(route.says)
          return new Response(JSON.stringify(answer.json ?? {}), {
            status: answer.status ?? 200,
            headers: { 'content-type': 'application/json', ...answer.headers },
          })
        }
        const secrets = new Map(Object.entries(given.keychain ?? {}))
        const here = <A>(work: () => A) =>
          Effect.suspend(() => (world.away === undefined ? Effect.sync(work) : Effect.fail(new SecretsUnavailable({ reason: world.away }))))
        const layer = Connections.layer.pipe(
          Layer.provide(
            Layer.mergeAll(
              Layer.succeed(
                Secrets,
                Secrets.of({
                  set: (id, value) => here(() => void secrets.set(id, value)),
                  get: (id) => here(() => secrets.get(id) ?? null),
                  remove: (id) => here(() => void secrets.delete(id)),
                }),
              ),
              Layer.succeed(
                Connectors,
                Connectors.of({
                  products: Object.values(products).filter((info) => info.make !== null),
                  fetch,
                  clientIds: given.clientIds ?? {},
                  callbackPort: 0,
                  ...(given.appSlug === undefined ? {} : { appSlug: given.appSlug }),
                  cliToken: (tool, host) =>
                    Effect.suspend(() => {
                      const says = next(world.clis[`${tool} ${host}`] ?? [null])
                      return says === false
                        ? Effect.fail(new CliUnanswered({ tool, message: `${tool} didn’t answer (SIGTERM)` }))
                        : Effect.succeed(says)
                    }),
                }),
              ),
            ),
          ),
        )
        return Effect.gen(function* () {
          const connections = yield* Connections
          const sql = yield* SqlClient.SqlClient
          const flows: Array<string> = []
          const connection = (at: number) =>
            Effect.map(
              sql.unsafe<{ id: string }>('SELECT id FROM connections ORDER BY rowid'),
              (all) => all[at]?.id ?? `conn_${'0'.repeat(30)}99`,
            )
          const again = (at: number | undefined) =>
            at === undefined ? Effect.succeed({}) : Effect.map(connection(at), (connectionId) => ({ connectionId }))
          const by = { actorId: PERSON as never }
          const take = (step: Step): Effect.Effect<unknown, unknown, SqlClient.SqlClient> =>
            Effect.gen(function* () {
              const now = step as never as Record<string, never>
              switch (step.do) {
                case 'routes':
                  world.routes = step.routes
                  return null
                case 'clis':
                  world.clis = step.clis
                  return null
                case 'token': {
                  const { again: at, do: _, ...rest } = step
                  return yield* connections.connectToken({
                    ...(rest as never as { product: never; token: string }),
                    ...(yield* again(at)),
                    ...by,
                  })
                }
                case 'cli':
                  return yield* connections.connectCli({
                    product: now.product as never,
                    webUrl: step.webUrl,
                    ...(yield* again(step.again)),
                    ...by,
                  })
                case 'sign in': {
                  const start = yield* connections.startSignIn({
                    product: now.product as never,
                    ...(step.webUrl === undefined ? {} : { webUrl: step.webUrl }),
                    ...(yield* again(step.again)),
                    ...by,
                  })
                  flows.push(start.flowId)
                  yield* settle
                  return start.kind === 'browser'
                    ? { kind: start.kind, url: start.url.replace(/&(state|code_challenge|redirect_uri)=[^&]*/g, '') }
                    : start
                }
                case 'flow': {
                  let state = yield* connections.signIn(flows[step.flow] ?? 'none')
                  while (step.ended === true && state.state === 'waiting') {
                    yield* settle
                    state = yield* connections.signIn(flows[step.flow] ?? 'none')
                  }
                  return state
                }
                case 'cancel':
                  return (yield* connections.cancelSignIn(flows[step.flow] ?? 'none')) ?? null
                case 'advance':
                  yield* settle
                  yield* TestClock.adjust(step.ms)
                  yield* settle
                  return null
                case 'check':
                  return yield* connections.check(yield* connection(step.connection), step.project)
                case 'push cause':
                  return yield* connections.pushCause(yield* connection(step.connection), step.path)
                case 'account': {
                  const { host, tracker } = yield* connections.adapters(yield* connection(step.connection))
                  return yield* (host ?? tracker)?.account ?? Effect.succeed(null)
                }
                case 'remove':
                  return (yield* connections.remove(yield* connection(step.connection), by.actorId)) ?? null
                case 'while there':
                  return Option.getOrNull(yield* connections.whileThere(yield* connection(step.connection), Effect.succeed('there')))
                case 'guide':
                  return yield* connections.guide(step.service as never)
                case 'find':
                  return yield* connections.findServer(step.service as never, step.typed ?? '')
                case 'list':
                  return yield* connections.list
                case 'places':
                  return yield* connections.places
                case 'trackers':
                  return (yield* connections.trackers).map(({ connectionId, product, workspace }) => ({ connectionId, product, workspace }))
                case 'host of': {
                  const found = yield* connections.hostOf(step.remotes, { fromCli: step.fromCli === true })
                  return found === null ? null : { connectionId: found.connectionId, path: found.path, remote: found.remote }
                }
                case 'place of':
                  return yield* connections.placeOf(step.of)
                case 'resolve': {
                  const found = yield* connections.resolve(step.of)
                  return found === null
                    ? null
                    : {
                        connectionId: found.connectionId,
                        ref: found.ref,
                        host: found.host !== undefined,
                        tracker: found.tracker !== undefined,
                      }
                }
                case 'keychain':
                  world.away = step.away
                  if (step.lose !== undefined) secrets.delete(yield* connection(step.lose))
                  if (step.keep !== undefined) secrets.set(yield* connection(step.keep[0]), step.keep[1])
                  return null
                case 'sql':
                  yield* sql.unsafe('PRAGMA foreign_keys = OFF')
                  yield* sql.unsafe(step.sql.replaceAll('$FOLDER', folder))
                  yield* sql.unsafe('PRAGMA foreign_keys = ON')
                  return null
                case 'together':
                  return yield* Effect.forEach(step.steps, told, { concurrency: 'unbounded' })
              }
            })
          const told = (step: Step) =>
            Effect.map(Effect.exit(take(step)), (exit) =>
              Exit.isSuccess(exit) ? exit.value : failure(Option.getOrElse(Cause.findErrorOption(exit.cause), () => exit.cause)),
            )
          const each: Array<unknown> = []
          // What it does by itself as it starts is over first.
          yield* settle
          for (const step of steps) {
            sent = []
            const gave = yield* told(step)
            each.push({ gave, sent: sent.toSorted((a, b) => (a < b ? -1 : 1)) })
          }
          yield* settle
          return {
            steps: each,
            connections: yield* sql.unsafe('SELECT * FROM connections ORDER BY rowid').values,
            facts: yield* sql.unsafe(
              'SELECT type, project_id, aggregate_type, aggregate_id, aggregate_revision, payload, actor_id, command_id FROM record_events ORDER BY sequence',
            ).values,
            held: yield* sql.unsafe(
              'SELECT id, connection_id, revision FROM external_links UNION ALL SELECT id, connection_id, revision FROM issue_drafts ORDER BY 1',
            ).values,
            keychain: [...secrets.entries()].toSorted(([a], [b]) => (a < b ? -1 : 1)),
          }
        }).pipe(Effect.provide(layer))
      })
      vector(name, { ...given, steps }, output)
    }),
  )

const AT = '2026-11-01T09:00:00.000Z'
const id = (prefix: string, n = 1) => `${prefix}_${String(n).padStart(32, '0')}`

const SYSTEM = `INSERT INTO actors (id, kind, display_name, created_at) VALUES ('${id('act', 2)}', 'system', 'Althar', '${AT}')`

/** A project of one repository, with its remotes, and where it is here. */
const project = (n: number, name: string, remotes: ReadonlyArray<string>, path: string | null = null, target: string | null = null) => [
  `INSERT INTO projects (id, name, slug, created_by_actor_id, created_at) VALUES ('${id('proj', n)}', '${name}', 'p${n}', '${PERSON}', '${AT.replace('09:00', `09:0${n}`)}')`,
  `INSERT INTO repository_bindings (id, project_id, slug, role, display_name, remote_fingerprints, created_at, change_target)
    VALUES ('${id('repo', n)}', '${id('proj', n)}', 'main', 'main', 'main', '${JSON.stringify(remotes)}', '${AT}', ${target === null ? 'NULL' : `'${target}'`})`,
  ...(path === null
    ? []
    : [
        `INSERT INTO repository_locations (id, project_id, binding_id, device_id, kind, path, state, created_at)
    VALUES ('${id('loc', n)}', '${id('proj', n)}', '${id('repo', n)}', '${DEVICE}', 'primary', '${path}', 'ready', '${AT}')`,
      ]),
]

/** A clone with these remotes, by name, and its own config's lines. */
const clone = (at: string, remotes: Readonly<Record<string, string>>, more = '') => ({
  [`${at}/.git/HEAD`]: 'ref: refs/heads/main\n',
  [`${at}/.git/objects`]: null,
  [`${at}/.git/refs`]: null,
  [`${at}/.git/config`]: `[core]\n\trepositoryformatversion = 0\n${Object.entries(remotes)
    .map(([name, url]) => `[remote "${name}"]\n\turl = ${url}\n\tfetch = +refs/heads/*:refs/remotes/${name}/*\n`)
    .join('')}${more}`,
})

const API = 'https://api.github.com'
const USER = `GET ${API}/user`
const TOKENS = 'POST https://github.com/login/oauth/access_token'
const refused: Answer = { status: 401, json: { message: 'Bad credentials' } }
const you: Answer = { json: { id: 5, login: 'you', name: 'You Person' } }
const other: Answer = { json: { id: 6, login: 'someone', name: null } }

/** GitHub, knowing these tokens as whom they answer. */
const knows = (tokens: Readonly<Record<string, ReadonlyArray<Answer>>>): ReadonlyArray<Route> => [
  ...Object.entries(tokens).map(([token, says]) => ({ on: USER, token, says })),
  { on: USER, says: [refused] },
]

const device: Route = {
  on: 'POST https://github.com/login/device/code',
  says: [
    {
      json: {
        device_code: 'the device',
        user_code: 'ABCD-1234',
        verification_uri: 'https://github.com/login/device',
        expires_in: 900,
        interval: 5,
      },
    },
  ],
}
const waits: Answer = { json: { error: 'authorization_pending' } }
/** What a sign-in hands over: a token that runs out in eight hours, and what renews it. */
const handsOver = (n: number, scope?: string): Answer => ({
  json: {
    access_token: `made-up-access-${n}`,
    refresh_token: `made-up-refresh-${n}`,
    expires_in: 28_800,
    ...(scope === undefined ? {} : { scope }),
  },
})
const HOURS_8 = 8 * 60 * 60 * 1000
const GITHUB = { clientIds: { github: 'the-app', linear: 'the-linear-app' }, appSlug: 'althar-app' } as const

// Not on Windows: the clones here are read by git where its paths are Linux's.
describe.skipIf(process.platform === 'win32')('connections, as vectors', () => {
  afterAll(kept)

  case_(
    'a token connects, once for an account, and is taken back whole',
    { seed: [SYSTEM], routes: knows({ 'made-up-first': [you], 'made-up-second': [you], 'made-up-other': [other] }) },
    [
      { do: 'token', product: 'github', token: '  made-up-first \n' },
      { do: 'list' },
      { do: 'token', product: 'github', token: 'made-up-second', webUrl: 'https://github.com/' },
      { do: 'token', product: 'github', token: 'made-up-other' },
      { do: 'token', product: 'github', token: 'made-up-wrong' },
      { do: 'token', product: 'github', token: 'made-up-other', again: 0 },
      { do: 'token', product: 'github', token: 'made-up-first', again: 0, user: ' me ' },
      { do: 'token', product: 'github', token: 'made-up-first', again: 7 },
      { do: 'while there', connection: 0 },
      { do: 'remove', connection: 0 },
      { do: 'while there', connection: 0 },
      { do: 'remove', connection: 0 },
      { do: 'account', connection: 0 },
      { do: 'check', connection: 0 },
      { do: 'list' },
      { do: 'keychain', away: 'It is locked.' },
      { do: 'token', product: 'github', token: 'made-up-first' },
      { do: 'account', connection: 1 },
      { do: 'check', connection: 1 },
      { do: 'remove', connection: 1 },
    ],
  )

  case_(
    'a product no address is given for isn’t connected, nor one that has no sign-in in the browser here',
    { seed: [SYSTEM], routes: [] },
    [
      { do: 'token', product: 'clickup', token: 'made-up-first' },
      { do: 'token', product: 'gitlab', token: 'made-up-first', webUrl: 'https://code.example.org/' },
      { do: 'sign in', product: 'github' },
      { do: 'sign in', product: 'trello' },
      { do: 'sign in', product: 'github', again: 3 },
      { do: 'flow', flow: 0 },
      { do: 'cancel', flow: 0 },
    ],
  )

  case_(
    'a sign-in on the service’s page is followed to its connection, and renewed as it runs out',
    {
      ...GITHUB,
      seed: [SYSTEM],
      routes: [
        device,
        { on: TOKENS, says: [waits, handsOver(1, 'repo, read:org'), handsOver(2)] },
        ...knows({ 'made-up-access-1': [you], 'made-up-access-2': [you] }),
      ],
    },
    [
      { do: 'sign in', product: 'github' },
      { do: 'flow', flow: 0 },
      { do: 'advance', ms: 5000 },
      { do: 'flow', flow: 0 },
      { do: 'advance', ms: 5000 },
      { do: 'flow', flow: 0, ended: true },
      { do: 'list' },
      { do: 'account', connection: 0 },
      { do: 'check', connection: 0 },
      { do: 'advance', ms: HOURS_8 - 5 * 60 * 1000 + 1 },
      { do: 'flow', flow: 0 },
      {
        do: 'together',
        steps: [
          { do: 'account', connection: 0 },
          { do: 'account', connection: 0 },
        ],
      },
      { do: 'check', connection: 0 },
    ],
  )

  case_(
    'a renewal its service refuses signs the connection out, and one that didn’t answer doesn’t',
    {
      ...GITHUB,
      seed: [SYSTEM],
      routes: [
        device,
        {
          on: TOKENS,
          says: [handsOver(1), { status: 503, json: {} }, { json: { error: 'invalid_grant', error_description: 'It was used.' } }],
        },
        ...knows({ 'made-up-access-1': [you] }),
      ],
    },
    [
      { do: 'sign in', product: 'github' },
      { do: 'advance', ms: 5000 },
      { do: 'flow', flow: 0, ended: true },
      { do: 'advance', ms: HOURS_8 },
      { do: 'account', connection: 0 },
      { do: 'list' },
      { do: 'account', connection: 0 },
      { do: 'list' },
      { do: 'account', connection: 0 },
      { do: 'host of', remotes: ['https://github.com/meridian/api.git'], fromCli: true },
    ],
  )

  case_(
    'a sign-in declined, run out, for another account or let go of makes no connection',
    {
      ...GITHUB,
      seed: [SYSTEM],
      routes: [
        device,
        {
          on: TOKENS,
          says: [
            { json: { error: 'access_denied' } },
            { json: { error: 'expired_token' } },
            { json: { error: 'incorrect_client_credentials', error_description: 'Not that app.' } },
            handsOver(1),
            waits,
          ],
        },
        ...knows({ 'made-up-first': [you], 'made-up-access-1': [other] }),
      ],
    },
    [
      ...[0, 1, 2].flatMap((flow): ReadonlyArray<Step> => [
        { do: 'sign in', product: 'github' },
        { do: 'advance', ms: 5000 },
        { do: 'flow', flow, ended: true },
      ]),
      { do: 'token', product: 'github', token: 'made-up-first' },
      { do: 'sign in', product: 'linear', again: 0 },
      { do: 'advance', ms: 5000 },
      { do: 'flow', flow: 3, ended: true },
      { do: 'sign in', product: 'github' },
      { do: 'cancel', flow: 4 },
      { do: 'flow', flow: 4 },
      { do: 'sign in', product: 'linear' },
      { do: 'advance', ms: 10 * 60 * 1000 },
      { do: 'flow', flow: 5, ended: true },
      { do: 'flow', flow: 0 },
      { do: 'advance', ms: 10 * 60 * 1000 + 1 },
      { do: 'flow', flow: 5 },
      { do: 'sign in', product: 'linear' },
      { do: 'flow', flow: 5 },
      { do: 'list' },
    ],
  )

  case_(
    'a sign-in refused is looked at once more, and once for those refused together',
    {
      seed: [SYSTEM],
      routes: knows({ 'made-up-first': [you, refused, you, you, refused, { status: 500, json: { message: 'Down' } }, you] }),
    },
    [
      { do: 'token', product: 'github', token: 'made-up-first' },
      { do: 'account', connection: 0 },
      { do: 'account', connection: 0 },
      { do: 'routes', routes: knows({ 'made-up-first': [refused] }) },
      {
        do: 'together',
        steps: [
          { do: 'account', connection: 0 },
          { do: 'account', connection: 0 },
          { do: 'account', connection: 0 },
        ],
      },
      { do: 'list' },
      { do: 'account', connection: 0 },
      { do: 'host of', remotes: ['git@github.com:meridian/api.git'] },
      { do: 'host of', remotes: ['git@github.com:meridian/api.git'], fromCli: true },
      { do: 'place of', of: 'git@github.com:meridian/api.git' },
      { do: 'token', product: 'github', token: 'made-up-second', again: 0 },
      { do: 'routes', routes: knows({ 'made-up-second': [you] }) },
      { do: 'token', product: 'github', token: 'made-up-second', again: 0 },
      { do: 'host of', remotes: ['git@github.com:meridian/api.git'] },
      { do: 'keychain', lose: 0 },
      { do: 'check', connection: 0 },
      { do: 'account', connection: 0 },
      { do: 'list' },
    ],
  )

  case_(
    'gh’s sign-in is taken where it may go, and again once its copy is refused',
    {
      seed: [SYSTEM],
      clis: { 'gh github.com': ['gho_from_gh'] },
      routes: knows({ gho_from_gh: [you], gho_newer: [you], gho_other: [other] }),
    },
    [
      { do: 'cli', product: 'github', webUrl: 'http://github.com' },
      { do: 'cli', product: 'github', webUrl: 'https://github.com:8443' },
      { do: 'cli', product: 'github', webUrl: 'https://github.com/elsewhere' },
      { do: 'cli', product: 'github', webUrl: 'https://someone@github.com' },
      { do: 'cli', product: 'github', webUrl: 'https://code.example.org' },
      { do: 'cli', product: 'github', webUrl: 'no address' },
      { do: 'cli', product: 'linear', webUrl: 'https://linear.app' },
      { do: 'cli', product: 'gitlab', webUrl: 'https://gitlab.com' },
      { do: 'cli', product: 'github', webUrl: 'https://GitHub.com//' },
      { do: 'routes', routes: knows({ gho_newer: [you], gho_other: [other] }) },
      // The same token: the connection needs its person.
      { do: 'account', connection: 0 },
      { do: 'list' },
      { do: 'clis', clis: { 'gh github.com': ['gho_other'] } },
      { do: 'host of', remotes: ['https://github.com/meridian/api'], fromCli: true },
      { do: 'clis', clis: { 'gh github.com': [false] } },
      { do: 'host of', remotes: ['https://github.com/meridian/api'], fromCli: true },
      { do: 'cli', product: 'github', webUrl: 'https://github.com' },
      { do: 'clis', clis: { 'gh github.com': ['gho_newer'] } },
      { do: 'host of', remotes: ['https://github.com/meridian/api'] },
      { do: 'host of', remotes: ['https://github.com/meridian/api'], fromCli: true },
      { do: 'list' },
      // Its copy refused again, the tool's newer one takes over by itself.
      { do: 'clis', clis: { 'gh github.com': ['gho_newest'] } },
      { do: 'routes', routes: knows({ gho_newest: [you] }) },
      { do: 'account', connection: 0 },
      { do: 'routes', routes: knows({}) },
      { do: 'clis', clis: { 'gh github.com': [false] } },
      { do: 'account', connection: 0 },
      { do: 'list' },
    ],
  )

  case_(
    'a connection made before Althar noted its tool is known by its token',
    {
      seed: [
        SYSTEM,
        `INSERT INTO connections (id, device_id, product, web_url, api_url, account_id, account_login, auth, credential_ref, state, created_at, updated_at)
          VALUES ('${id('conn')}', '${DEVICE}', 'github', 'https://github.com', '${API}', '5', 'you', 'token', '${id('conn')}', 'reauth_required', '${AT}', '${AT}')`,
        `INSERT INTO connections (id, device_id, product, web_url, api_url, account_id, account_login, auth, credential_ref, state, created_at, updated_at, workspace_key)
          VALUES ('${id('conn', 2)}', '${DEVICE}', 'linear', 'https://linear.app', 'https://api.linear.app', 'u1', 'mate', 'token', '${id('conn', 2)}', 'reauth_required', '${AT}', '${AT}', 'fnt')`,
      ],
      clis: { 'gh github.com': ['gho_newer'] },
      routes: knows({ gho_newer: [you] }),
    },
    [
      { do: 'list' },
      { do: 'host of', remotes: ['https://github.com/meridian/api'], fromCli: true },
      { do: 'keychain', keep: [0, '{"kind":"token","token":"made-up-first","user":null}'] },
      { do: 'host of', remotes: ['https://github.com/meridian/api'], fromCli: true },
      { do: 'keychain', keep: [0, '{"kind":"token","token":"gho_from_gh","user":null}'] },
      { do: 'host of', remotes: ['nowhere', 'https://github.com/meridian/api'], fromCli: true },
      { do: 'keychain', keep: [0, 'not a token'] },
      { do: 'account', connection: 0 },
      { do: 'list' },
    ],
  )

  const places = [
    ...project(1, 'Shop', ['https://github.com/stored/shop'], '$FOLDER/shop'),
    ...project(2, 'Fork', ['https://github.com/you/api'], '$FOLDER/fork', 'upstream_branch'),
    ...project(3, 'Ours', ['https://code.example.org/git/team/tools.git', 'https://code.example.org/git/team/other'], null),
    ...project(4, 'Gone', ['https://github.com/meridian/gone'], '$FOLDER/gone'),
    `UPDATE projects SET archived_at = '${AT}' WHERE id = '${id('proj', 4)}'`,
  ]
  const clones = {
    ...clone(
      'shop',
      { origin: 'git@github.com:Meridian/shop.git', mirror: 'https://gitlab.com/meridian/shop' },
      '[user]\n\temail = you@example.org\n',
    ),
    ...clone('fork', { upstream: 'https://github.com/meridian/api', origin: 'https://github.com/you/api' }),
    'home/.gitconfig': '[user]\n\temail = home@example.org\n',
  }

  case_(
    'where the projects’ code is, and what connecting a service starts from',
    {
      seed: [SYSTEM, ...places],
      files: clones,
      clis: { 'gh github.com': ['gho_from_gh'], 'glab gitlab.com': [false] },
      routes: [
        ...knows({ gho_from_gh: [{ ...you, headers: { 'x-oauth-scopes': 'repo, read:org' } }] }),
        { on: 'GET https://code.example.org/api/v4/version', says: [{ ...refused, headers: { 'x-gitlab-meta': '{}' } }] },
        { on: 'GET https://code.example.org/git/api/v4/version', says: [{ json: { version: '17.1', revision: 'abc' } }] },
        { on: 'GET https://code.example.org/git/api/v4/user', says: [{ json: { id: 9, username: 'mate', name: 'Mate' } }] },
      ],
    },
    [
      { do: 'places' },
      { do: 'guide', service: 'github' },
      { do: 'guide', service: 'gitlab' },
      { do: 'guide', service: 'bitbucket' },
      { do: 'guide', service: 'linear' },
      { do: 'guide', service: 'trello' },
      { do: 'guide', service: 'jira' },
      { do: 'find', service: 'gitlab', typed: 'code.example.org/git' },
      { do: 'find', service: 'github', typed: 'https://github.com' },
      { do: 'find', service: 'github', typed: 'nowhere at all' },
      { do: 'place of', of: 'https://github.com/meridian/api.git' },
      { do: 'place of', of: 'https://code.example.org/git/team/tools' },
      { do: 'place of', of: '/home/you/api' },
      { do: 'cli', product: 'github', webUrl: 'https://github.com' },
      { do: 'check', connection: 0 },
      { do: 'check', connection: 0, project: 'Shop' },
      { do: 'push cause', connection: 0, path: ['meridian', 'api'] },
      { do: 'cli', product: 'gitlab', webUrl: 'https://code.example.org/git' },
      { do: 'token', product: 'gitlab', webUrl: 'https://code.example.org/git/', token: 'made-up-first' },
      { do: 'places' },
      { do: 'guide', service: 'gitlab' },
      { do: 'clis', clis: { 'glab code.example.org': ['made-up-from-glab'] } },
      { do: 'cli', product: 'gitlab', webUrl: 'https://code.example.org/git' },
      { do: 'place of', of: 'https://code.example.org/git/team/tools' },
      { do: 'place of', of: 'git@code.example.org:team/tools.git' },
      { do: 'host of', remotes: ['git@code.example.org:team/tools.git'] },
      { do: 'resolve', of: 'https://code.example.org/git/team/tools/-/merge_requests/3' },
    ],
  )

  case_(
    'a browser sign-in that would lose what its connection reaches leaves it as it was',
    {
      ...GITHUB,
      seed: [
        SYSTEM,
        ...project(1, 'Shop', ['https://github.com/meridian/shop', 'https://github.com/meridian/api', 'https://github.com/you/own']),
      ],
      routes: [
        device,
        { on: TOKENS, says: [handsOver(1), handsOver(2), handsOver(3)] },
        ...['made-up-access-1', 'made-up-access-2', 'made-up-access-3'].map((token): Route => ({
          on: `GET ${API}/user/installations?per_page=100&page=1`,
          token,
          says: [{ json: { installations: [{ id: 1, account: { login: 'you' }, repository_selection: 'all' }] } }],
        })),
        ...['meridian/shop', 'meridian/api', 'you/own'].map((path): Route => ({
          on: `GET ${API}/repos/${path}`,
          token: 'made-up-first',
          says: [
            {
              json: { id: 1, full_name: path, default_branch: 'main', html_url: `https://github.com/${path}`, permissions: { push: true } },
              headers: { 'x-oauth-scopes': 'repo' },
            },
          ],
        })),
        ...knows({
          'made-up-first': [{ ...you, headers: { 'x-oauth-scopes': 'repo' } }],
          'made-up-access-1': [you],
          'made-up-access-2': [you],
        }),
      ],
    },
    [
      { do: 'token', product: 'github', token: 'made-up-first' },
      { do: 'sign in', product: 'github' },
      { do: 'advance', ms: 5000 },
      { do: 'flow', flow: 0, ended: true },
      { do: 'list' },
      { do: 'keychain', lose: 0 },
      { do: 'sign in', product: 'github', again: 0 },
      { do: 'advance', ms: 5000 },
      { do: 'flow', flow: 1, ended: true },
      { do: 'list' },
    ],
  )

  const task = [
    ...project(1, 'Shop', ['https://github.com/meridian/shop']),
    `INSERT INTO tasks (id, project_id, title, slug, state, created_by_actor_id, created_at) VALUES ('${id('task')}', '${id('proj')}', 'One', 'one', 'ready', '${PERSON}', '${AT}')`,
  ]
  const removed = (n: number, account: string, workspace: string | null, product = 'linear', web = 'https://linear.app') =>
    `INSERT INTO connections (id, device_id, product, web_url, api_url, account_id, account_login, auth, credential_ref, state, created_at, updated_at, workspace_key)
      VALUES ('${id('conn', n)}', '${DEVICE}', '${product}', '${web}', '${web}', '${account}', 'was', 'token', 'gone', 'removed', '${AT}', '${AT}', ${workspace === null ? 'NULL' : `'${workspace}'`})`
  const link = (n: number) =>
    `INSERT INTO external_links (id, project_id, task_id, connection_id, product, kind, external_id, ref, key, url, created_at, updated_at)
      VALUES ('${id('xlink', n)}', '${id('proj')}', '${id('task')}', '${id('conn', n)}', 'linear', 'issue', 'x${n}', 'x${n}', 'X-${n}', 'https://linear.app/x/${n}', '${AT}', '${AT}')`
  const linear = (key: string, user = 'u1'): Answer => ({
    json: { data: { viewer: { id: user, name: 'mate', displayName: 'mate' }, organization: { urlKey: key, name: key.toUpperCase() } } },
  })
  case_(
    'a connection made again takes what one removed before it held, and no other’s',
    {
      seed: [
        SYSTEM,
        ...task,
        removed(1, 'u1', null),
        removed(2, 'u2', 'fnt'),
        removed(3, 'u1', 'other'),
        removed(4, 'u2', null),
        ...[1, 2, 3, 4].map(link),
      ],
      routes: [
        { on: 'POST https://api.linear.app/graphql', token: 'made-up-first', says: [linear('fnt')] },
        { on: 'POST https://api.linear.app/graphql', token: 'made-up-other', says: [linear('other')] },
        { on: 'POST https://api.linear.app/graphql', says: [linear('fnt', 'u9')] },
      ],
    },
    [
      { do: 'token', product: 'linear', token: 'made-up-first' },
      { do: 'token', product: 'linear', token: 'made-up-other' },
      { do: 'token', product: 'linear', token: 'made-up-other', again: 4 },
      { do: 'token', product: 'linear', token: 'made-up-third', again: 4 },
      { do: 'trackers' },
      { do: 'resolve', of: 'https://linear.app/fnt/issue/FNT-1/words' },
      { do: 'resolve', of: 'https://linear.app/other/issue/FNT-1/words' },
      { do: 'resolve', of: 'https://linear.app/nowhere/issue/FNT-1/words' },
      { do: 'resolve', of: 'https://github.com/meridian/api/pull/4' },
      { do: 'resolve', of: 'https://example.org/' },
      { do: 'sql', sql: `UPDATE connections SET workspace_key = NULL, workspace_name = NULL WHERE rowid = 5` },
      { do: 'resolve', of: 'https://linear.app/nowhere/issue/FNT-1/words' },
      { do: 'check', connection: 4 },
      { do: 'list' },
    ],
  )

  case_(
    'a connection made again before is given what was left, once a launch, and learns its workspace',
    {
      seed: [
        SYSTEM,
        ...task,
        removed(1, 'u1', null),
        link(1),
        `INSERT INTO connections (id, device_id, product, web_url, api_url, account_id, account_login, auth, credential_ref, state, created_at, updated_at)
          VALUES ('${id('conn', 5)}', '${DEVICE}', 'linear', 'https://linear.app', 'https://api.linear.app', 'u1', 'mate', 'token', '${id('conn', 5)}', 'ready', '${AT}', '${AT}')`,
      ],
      keychain: { [id('conn', 5)]: '{"kind":"token","token":"made-up-first","user":null}' },
      routes: [
        { on: 'POST https://api.linear.app/graphql', says: [linear('fnt'), { json: { errors: [{ message: 'Down' }] } }, linear('fnt')] },
      ],
    },
    [{ do: 'list' }, { do: 'check', connection: 1 }, { do: 'account', connection: 1 }],
  )
})
