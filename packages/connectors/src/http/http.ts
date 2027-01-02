import { Clock, Duration, Effect, Option, Schema } from 'effect'

import { ConnectorFailed } from './errors'
import type { Product } from '../model/model'

/*
 * HTTP to a service's API, the way every adapter needs it: signed in by a
 * header asked for on each call (so a refreshed token is used), bounded in
 * time, every answer checked against a schema, and every failure classified
 * (`ConnectorFailed`). A GET can be cached by its ETag, so asking "anything
 * new?" of an unchanged resource is cheap, and free of GitHub's rate limit.
 */

/** `fetch`, or a stand-in for it in tests. */
export type Fetch = (input: string, init?: RequestInit) => Promise<Response>

/** Trim a URL's trailing separators in linear time, including on untrusted input. */
export const withoutTrailingSlashes = (value: string): string => {
  let end = value.length
  while (end > 0 && value[end - 1] === '/') end--
  return value.slice(0, end)
}

export interface HttpOptions {
  readonly product: Product
  readonly fetch: Fetch
  /** The `Authorization` header, asked for on each call. */
  readonly authorization: Effect.Effect<string, ConnectorFailed>
  /** Headers every call carries, such as the API's version. */
  readonly headers?: Readonly<Record<string, string>>
  readonly timeout?: Duration.Input
  /** Whether the service leaves an answer of 304 out of what it counts against the account: GitHub does. */
  readonly freeWhenUnchanged?: boolean
}

/**
 * What a service lets an account ask of it, as far as Althar knows: the
 * requests it counted against the account since this connection began, and,
 * where the service says so in its headers, how many it allows an hour,
 * how many are left and when that renews. A 304 isn't counted where the
 * service doesn't count one (GitHub's), so asking "anything new?" costs
 * nothing.
 */
export interface Allowance {
  readonly counted: number
  readonly limit?: number
  readonly remaining?: number
  /** When the allowance renews, as ISO 8601. */
  readonly resetAt?: string
}

const numberHeader = (headers: Headers, ...names: ReadonlyArray<string>): number | undefined => {
  for (const name of names) {
    const value = headers.get(name)
    if (value !== null && value.trim() !== '' && Number.isFinite(Number(value))) return Number(value)
  }
  return undefined
}

const isoDate = (milliseconds: number): string | undefined => {
  const date = new Date(milliseconds)
  return Number.isFinite(date.getTime()) ? date.toISOString() : undefined
}

const quotaResetAt = (headers: Headers, now: number): string | undefined => {
  const reset = numberHeader(headers, 'x-ratelimit-reset', 'ratelimit-reset')
  // A time in seconds since the epoch (GitHub's, GitLab's), or the seconds left (Bitbucket's).
  return reset === undefined ? undefined : isoDate(reset < 1_000_000_000 ? now + reset * 1000 : reset * 1000)
}

/** The numbers a service's rate-limit headers carry, under either of the names services use. */
export const allowanceHeaders = (headers: Headers, now: number): Omit<Allowance, 'counted'> => {
  const limit = numberHeader(headers, 'x-ratelimit-limit', 'ratelimit-limit')
  const remaining = numberHeader(headers, 'x-ratelimit-remaining', 'ratelimit-remaining')
  const resetAt = quotaResetAt(headers, now)
  return {
    ...(limit === undefined ? {} : { limit }),
    ...(remaining === undefined ? {} : { remaining }),
    ...(resetAt === undefined ? {} : { resetAt }),
  }
}

export interface Http {
  /** One bounded JSON response, without following redirects with the connection's credential. */
  request(
    method: string,
    url: string,
    body?: unknown,
  ): Effect.Effect<{ readonly status: number; readonly headers: Headers; readonly body: unknown }, ConnectorFailed>
  /** What the service has let this connection ask of it so far. */
  allowance(): Allowance
  /** A JSON call, its answer read by `schema`. */
  json<A>(schema: Schema.Codec<A, unknown>, method: string, url: string, body?: unknown): Effect.Effect<A, ConnectorFailed>
  /** A POST of bytes, such as a picture, of their type; its JSON answer read by `schema`. */
  upload<A>(schema: Schema.Codec<A, unknown>, url: string, bytes: Uint8Array, mediaType: string): Effect.Effect<A, ConnectorFailed>
  /** A JSON GET, answered from the cache when its ETag says nothing changed. */
  cached<A>(schema: Schema.Codec<A, unknown>, url: string): Effect.Effect<A, ConnectorFailed>
  /**
   * A call whose answer is text, such as a log. A redirect is followed here,
   * not by `fetch`: the sign-in goes only to the service's own origin, never
   * to storage elsewhere that a log is sent to.
   */
  bytes(url: string, maxBytes: number): Effect.Effect<Uint8Array, ConnectorFailed>
  text(url: string): Effect.Effect<string, ConnectorFailed>
  /** A GET whose answer is its headers, such as who Bitbucket Data Center says is signed in. */
  headers(url: string): Effect.Effect<Headers, ConnectorFailed>
  /** A GraphQL query or mutation; its `data` read by `schema`, its `errors` classified. */
  graphql<A>(
    schema: Schema.Codec<A, unknown>,
    url: string,
    query: string,
    variables?: Readonly<Record<string, unknown>>,
  ): Effect.Effect<A, ConnectorFailed>
}

/**
 * How many pages of a listing are followed, at most: ten of a hundred, a
 * thousand places to file an issue, is more than anyone picks from, and
 * keeps an account that sees a whole company's from asking without end.
 */
export const PAGES_FOLLOWED = 10

/** One page of a listing: what it holds, and where the next starts, if there is one. */
export interface Page<A, At> {
  readonly items: ReadonlyArray<A>
  readonly next: At | undefined
}

/**
 * A listing, page after page from `first`, for at most `limit` pages. The
 * bound keeps one pathological list, such as a pull request with thousands of
 * comments, from stalling a read; a listing with more is said to be left
 * partly unread, rather than look whole.
 */
export const paged = <A, At>(
  first: At,
  page: (at: At) => Effect.Effect<Page<A, At>, ConnectorFailed>,
  limit = PAGES_FOLLOWED,
): Effect.Effect<ReadonlyArray<A>, ConnectorFailed> =>
  Effect.gen(function* () {
    const all: Array<A> = []
    let at: At | undefined = first
    for (let read = 0; read < limit && at !== undefined; read++) {
      const { items, next }: Page<A, At> = yield* page(at)
      all.push(...items)
      at = next
    }
    if (at !== undefined) yield* Effect.logWarning(`A listing reached its ${limit}-page bound: more may have been left unread`)
    return all
  })

/** How much of a service's own words a failure keeps. */
const MESSAGE_KEPT = 300

const ErrorBody = Schema.Struct({
  message: Schema.optional(Schema.Unknown),
  error: Schema.optional(Schema.Unknown),
  // A list on GitHub and GraphQL; by field on Jira, beside its `errorMessages`.
  errors: Schema.optional(Schema.Union([Schema.Array(Schema.Unknown), Schema.Record(Schema.String, Schema.Unknown)])),
  errorMessages: Schema.optional(Schema.Array(Schema.String)),
  error_description: Schema.optional(Schema.String),
  // ClickUp's, beside its ECODE.
  err: Schema.optional(Schema.String),
})

/**
 * A message's words, however the service shapes it: a string, a list of
 * them (GitLab's "already exists"), or lists by field (GitLab's validation
 * errors, `{ title: ["can't be blank"] }`).
 */
const wordsOf = (said: unknown): string => {
  if (typeof said === 'string') return said
  if (Array.isArray(said))
    return said
      .map(wordsOf)
      .filter((words) => words !== '')
      .join('; ')
  if (typeof said === 'object' && said !== null)
    return Object.entries(said)
      .map(([field, words]) => {
        const text = wordsOf(words)
        return text === '' ? '' : field === 'base' ? text : `${field} ${text}`
      })
      .filter((words) => words !== '')
      .join('; ')
  return ''
}

/** Bitbucket Cloud's error: a message, and what it is about, in words or, for missing scopes, as data. */
const NestedError = Schema.Struct({ message: Schema.String, detail: Schema.optional(Schema.Unknown) })

/** Host errors are text, including HTML embedded inside a JSON message. Remove markup before decoding escaped text. */
export const plainError = (value: string): string =>
  value
    .replace(/<script\b[^>]*>[\s\S]*?<\/script[^>]*>|<style\b[^>]*>[\s\S]*?<\/style[^>]*>/gi, ' ')
    .replace(/<\/?[a-z][a-z0-9-]*(?:\s[^<>]*|\s*\/?)>/gi, ' ')
    .replace(/&#(x[0-9a-f]+|[0-9]+);/gi, (_, code: string) => {
      const n = code[0]?.toLowerCase() === 'x' ? parseInt(code.slice(1), 16) : Number(code)
      return n > 0 && n <= 0x10ffff ? String.fromCodePoint(n) : ''
    })
    .replace(
      /&(lt|gt|amp|quot|apos|nbsp);/gi,
      (_, name: string) => ({ lt: '<', gt: '>', amp: '&', quot: '"', apos: "'", nbsp: ' ' })[name.toLowerCase()] ?? '',
    )
    .replace(/\s+/g, ' ')
    .trim()
    .slice(0, MESSAGE_KEPT)

/** What a service said went wrong, from its JSON body or a line of plain words (Trello's), or the status's own words. */
const rawMessageOf = (body: string, fallback: string): string => {
  let json: unknown
  try {
    json = JSON.parse(body)
  } catch {
    // Not JSON: a line of plain words is the service's own; a page, or nothing, and the status says it.
    const said = body.trim()
    return said !== '' && !said.startsWith('<') && !said.includes('\n') ? said : fallback
  }
  // JSON of another shape says nothing Althar can read: the status says it.
  const parsed = Option.getOrUndefined(Schema.decodeUnknownOption(ErrorBody)(json))
  if (parsed === undefined) return fallback
  const first = parsed.errorMessages?.[0] ?? (parsed.errors === undefined ? undefined : Object.values(parsed.errors)[0])
  const detail =
    typeof first === 'string'
      ? first
      : typeof first === 'object' && first !== null && 'message' in first && typeof first.message === 'string'
        ? first.message
        : undefined
  const said = [wordsOf(parsed.message), detail].filter((part) => part !== undefined && part !== '').join(': ')
  if (said !== '') return said
  if (parsed.error_description !== undefined) return parsed.error_description
  if (parsed.err !== undefined && parsed.err !== '') return parsed.err
  if (typeof parsed.error === 'string') return parsed.error
  const nested = Option.getOrUndefined(Schema.decodeUnknownOption(NestedError)(parsed.error))
  const words = [nested?.message, typeof nested?.detail === 'string' ? nested.detail : '']
    .filter((part) => part !== undefined && part !== '')
    .join(': ')
  return words === '' ? fallback : words
}

export const messageOf = (body: string, fallback: string): string => plainError(rawMessageOf(body, fallback)) || plainError(fallback)

/** When a rate-limited call may be tried again, from whichever header the service sends. */
const retryAtOf = (headers: Headers, now: number): string | undefined => {
  const after = headers.get('retry-after')
  if (after !== null) {
    // Retry-After accepts delay-seconds or an HTTP-date, which starts with a weekday.
    const retryAt = /^\d+$/.test(after)
      ? isoDate(now + Number(after) * 1000)
      : /^[a-z]{3}/i.test(after)
        ? isoDate(Date.parse(after))
        : undefined
    if (retryAt !== undefined) return retryAt
  }
  // Linear's resets are times in milliseconds since the epoch: of the endpoint's own limit, of all requests, or of complexity.
  const linearReset = numberHeader(
    headers,
    'x-ratelimit-endpoint-requests-reset',
    'x-ratelimit-requests-reset',
    'x-ratelimit-complexity-reset',
  )
  return quotaResetAt(headers, now) ?? (linearReset === undefined ? undefined : isoDate(linearReset))
}

/** Classifies an answer that isn't a success; `fallback` is what it says where the answer has no words of its own. */
export const failureOf = (
  product: Product,
  status: number,
  headers: Headers,
  body: string,
  now: number,
  fallback = `${status}`,
): ConnectorFailed => {
  const message = messageOf(body, fallback)
  const limited = status === 429 || (status === 403 && (headers.get('x-ratelimit-remaining') === '0' || headers.has('retry-after')))
  if (limited) {
    const retryAt = retryAtOf(headers, now)
    return new ConnectorFailed({ product, reason: 'rate_limited', status, message, ...(retryAt === undefined ? {} : { retryAt }) })
  }
  const reason =
    status === 401
      ? 'unauthorized'
      : status === 403
        ? 'forbidden'
        : status === 404 || status === 410
          ? 'not_found'
          : status >= 500
            ? 'unreachable'
            : 'rejected'
  const size =
    /(?:less than|max(?:imum)?(?: allowed)?(?: attachment| file)? ?size(?: is|:)?\s*|exceeds?(?: the)?(?: maximum)?(?: attachment)?(?: size)?(?: of)?)\s*(\d+(?:\.\d+)?)\s*(MiB|MB|KiB|KB)/i.exec(
      message,
    )
  const uploadLimit =
    size === null
      ? undefined
      : Number(size[1]) *
        (/^m/i.test(size[2] ?? '') ? (/i/i.test(size[2] ?? '') ? 1024 * 1024 : 1_000_000) : /i/i.test(size[2] ?? '') ? 1024 : 1000)
  return new ConnectorFailed({ product, reason, status, message, ...(uploadLimit === undefined ? {} : { uploadLimit }) })
}

export const GraphqlError = Schema.Struct({
  message: Schema.String,
  type: Schema.optional(Schema.String),
  extensions: Schema.optional(Schema.Struct({ code: Schema.optional(Schema.String), type: Schema.optional(Schema.String) })),
})

/** Classifies a GraphQL `errors` entry: GitHub names a `type`, Linear an extension code. */
export const graphqlFailure = (product: Product, error: typeof GraphqlError.Type, status: number): ConnectorFailed => {
  const code = (error.type ?? error.extensions?.code ?? error.extensions?.type ?? '').toUpperCase()
  // The service failing as it worked on it (a 5xx, an internal error) is no refusal: a mutation may have gone through.
  const reason =
    status >= 500 || /INTERNAL/.test(code)
      ? 'unreachable'
      : /AUTHENTICATION|UNAUTHENTICATED/.test(code)
        ? 'unauthorized'
        : /RATE_?LIMIT/.test(code)
          ? 'rate_limited'
          : /FORBIDDEN|INSUFFICIENT_SCOPES/.test(code)
            ? 'forbidden'
            : /NOT_FOUND|ENTITY_NOT_FOUND/.test(code)
              ? 'not_found'
              : 'rejected'
  return new ConnectorFailed({ product, reason, message: plainError(error.message) || 'The service refused the request' })
}

/** Whether a GraphQL answer's `data` has any field that isn't null: what a mutation that failed part-way still answers. */
const answeredAny = (data: unknown): boolean =>
  data !== null && data !== undefined && (typeof data !== 'object' || Object.values(data).some((field) => field !== null))

class ResponseTooLarge extends Error {
  constructor(readonly limit: number) {
    super(`Response exceeds ${limit} byte size cap`)
  }
}

/** The statuses that send a call elsewhere, by their `Location`. */
const REDIRECTS = new Set([301, 302, 303, 307, 308])

/** How many redirects a call follows: GitHub's and Bitbucket's logs take one, to the storage that keeps them. */
const REDIRECTS_FOLLOWED = 5

/*
 * How many answers are kept by their ETags, and how much of their text in
 * all. Some URLs are asked for only a while, such as a commit's checks until
 * the next push, or comments since a time until there are newer ones: the
 * answers asked for least lately go first, so those stop being kept once
 * they aren't asked for, and what is polled now stays.
 */
export const ETAGS_KEPT = 500
export const ETAG_TEXT_KEPT = 16_000_000

export const makeHttp = (options: HttpOptions): Http => {
  const { product } = options
  const timeout = options.timeout ?? Duration.seconds(30)
  /** Answers by URL, with their ETags, the one asked for least lately first. */
  const etags = new Map<string, { readonly etag: string; readonly body: string }>()
  let etagText = 0
  const forget = (url: string) => {
    const known = etags.get(url)
    if (known === undefined) return
    etags.delete(url)
    etagText -= known.body.length
  }
  const keep = (url: string, answer: { readonly etag: string; readonly body: string }) => {
    forget(url)
    // An answer bigger than all that is kept is asked for whole each time.
    if (answer.body.length > ETAG_TEXT_KEPT) return
    etags.set(url, answer)
    etagText += answer.body.length
    for (const oldest of etags.keys()) {
      if (etags.size <= ETAGS_KEPT && etagText <= ETAG_TEXT_KEPT) break
      forget(oldest)
    }
  }

  /** What the service has counted, and last said of its allowance. */
  let allowance: Allowance = { counted: 0 }
  const meter = (status: number, headers: Headers, now: number) => {
    const free = status === 304 && options.freeWhenUnchanged === true
    allowance = { ...allowance, counted: allowance.counted + (free ? 0 : 1), ...allowanceHeaders(headers, now) }
  }

  const invalid = (detail: string) => new ConnectorFailed({ product, reason: 'invalid_response', message: detail.slice(0, MESSAGE_KEPT) })

  /**
   * One call: its status, headers and body, or why it never got an answer.
   * One `elsewhere`, off the service's origin, goes without its sign-in or
   * its headers; one asked to stay (`manual`) answers a redirect as itself.
   */
  const call = (
    method: string,
    url: string,
    init: {
      readonly body?: unknown
      /** Bytes sent as they are, of their type, in place of a JSON body. */
      readonly raw?: { readonly bytes: Uint8Array; readonly type: string }
      readonly accept?: string
      readonly etag?: string
      readonly manual?: boolean
      readonly elsewhere?: boolean
      readonly maxBytes?: number
    },
  ) =>
    Effect.gen(function* () {
      const headers: Record<string, string> =
        init.elsewhere === true
          ? { 'user-agent': 'Althar', accept: init.accept ?? 'application/json' }
          : {
              'user-agent': 'Althar',
              accept: init.accept ?? 'application/json',
              ...options.headers,
              authorization: yield* options.authorization,
            }
      if (init.body !== undefined) headers['content-type'] = 'application/json'
      if (init.raw !== undefined) headers['content-type'] = init.raw.type
      if (init.etag !== undefined) headers['if-none-match'] = init.etag
      const response = yield* Effect.tryPromise({
        try: (signal) =>
          options.fetch(url, {
            method,
            headers,
            signal,
            ...(init.manual === true ? { redirect: 'manual' as const } : {}),
            ...(init.body === undefined ? {} : { body: JSON.stringify(init.body) }),
            // A copy on an ArrayBuffer of its own, which `fetch` takes as a body wherever it runs.
            ...(init.raw === undefined ? {} : { body: Uint8Array.from(init.raw.bytes) }),
          }),
        catch: (error) => new ConnectorFailed({ product, reason: 'unreachable', message: String(error).slice(0, MESSAGE_KEPT) }),
      })
      meter(response.status, response.headers, yield* Clock.currentTimeMillis)
      let body = yield* Effect.tryPromise({
        try: async () => {
          const limit = init.maxBytes ?? 16 * 1024 * 1024
          const reader = response.body?.getReader()
          if (reader === undefined) return new Uint8Array()
          const chunks: Uint8Array[] = []
          let size = 0
          try {
            for (;;) {
              const next = await reader.read()
              if (next.done) break
              size += next.value.byteLength
              if (size > limit) throw new ResponseTooLarge(limit)
              chunks.push(next.value)
            }
          } finally {
            await reader.cancel()
          }
          const bytes = new Uint8Array(size)
          let offset = 0
          for (const chunk of chunks) {
            bytes.set(chunk, offset)
            offset += chunk.length
          }
          return bytes
        },
        catch: (error) =>
          new ConnectorFailed({
            product,
            reason: error instanceof ResponseTooLarge ? 'rejected' : 'unreachable',
            message: String(error).slice(0, MESSAGE_KEPT),
            ...(error instanceof ResponseTooLarge ? { sizeLimit: error.limit } : {}),
          }),
      })
      let text: string | undefined
      return {
        status: response.status,
        headers: response.headers,
        get body() {
          if (text === undefined) {
            text = new TextDecoder().decode(body)
            body = new Uint8Array()
          }
          return text
        },
        get bytes() {
          return text === undefined ? body : new TextEncoder().encode(text)
        },
      }
    }).pipe(
      Effect.timeoutOrElse({
        duration: timeout,
        orElse: () => Effect.fail(new ConnectorFailed({ product, reason: 'unreachable', message: 'The service did not answer in time' })),
      }),
    )

  /** An answer that should be a success, or its failure. */
  const success = (answer: { readonly status: number; readonly headers: Headers; readonly body: string }) =>
    answer.status >= 200 && answer.status < 300
      ? Effect.succeed(answer)
      : Effect.flatMap(Clock.currentTimeMillis, (now) => Effect.fail(failureOf(product, answer.status, answer.headers, answer.body, now)))

  const decode = <A>(schema: Schema.Codec<A, unknown>, body: string) =>
    Effect.try({ try: () => (body === '' ? null : (JSON.parse(body) as unknown)), catch: () => invalid('The answer was not JSON') }).pipe(
      Effect.flatMap((value) => Schema.decodeUnknownEffect(schema)(value)),
      Effect.mapError((error) => (error instanceof ConnectorFailed ? error : invalid(error.message))),
    )

  /** An address the service named, whole or from another; one that can't be read is an answer that can't be. */
  const addressOf = (named: string, from?: URL) =>
    Effect.try({ try: () => new URL(named, from), catch: () => invalid('The service named an address Althar can’t read') })

  const bytes = (url: string, maxBytes: number) =>
    Effect.gen(function* () {
      // `fetch` would send the sign-in on to wherever it is redirected (Electron's net.fetch does), and the storage a log is
      // kept in refuses a request signed twice: by its URL and by a token not its own. Each hop is asked here instead.
      let at = yield* addressOf(url)
      const { origin } = at
      for (let hop = 0; hop <= REDIRECTS_FOLLOWED; hop++) {
        const elsewhere = at.origin !== origin
        const answer = yield* call('GET', hop === 0 ? url : at.toString(), { accept: '*/*', manual: true, elsewhere, maxBytes })
        const location = REDIRECTS.has(answer.status) ? answer.headers.get('location') : null
        if (location === null) {
          if (answer.status >= 200 && answer.status < 300) return answer.bytes
          const now = yield* Clock.currentTimeMillis
          if (!elsewhere) return yield* Effect.fail(failureOf(product, answer.status, answer.headers, answer.body, now))
          // Storage elsewhere says why in its own XML, which isn't words Althar can read: where it was, and its status, are. Its
          // refusal is of the signed address it was sent to, not of Althar's sign-in, which never went there.
          const failed = failureOf(product, answer.status, answer.headers, answer.body, now, `${at.host} answered ${answer.status}`)
          return yield* Effect.fail(
            failed.reason === 'unauthorized' || failed.reason === 'forbidden'
              ? new ConnectorFailed({ product, reason: 'rejected', status: answer.status, message: failed.message })
              : failed,
          )
        }
        at = yield* addressOf(location, at)
      }
      return yield* Effect.fail(invalid(`The service redirected more than ${REDIRECTS_FOLLOWED} times`))
    })

  return {
    allowance: () => allowance,
    request: (method, url, body) =>
      Effect.gen(function* () {
        const answer = yield* call(method, url, { body, manual: true, maxBytes: 4 * 1024 * 1024 }).pipe(
          Effect.flatMap(success),
          Effect.mapError((error) =>
            error.sizeLimit !== undefined && method !== 'GET' && method !== 'HEAD'
              ? new ConnectorFailed({
                  product,
                  reason: 'invalid_response',
                  message: 'The write’s response exceeded its size cap; its outcome is uncertain.',
                  sizeLimit: error.sizeLimit,
                })
              : error,
          ),
        )
        return { status: answer.status, headers: answer.headers, body: yield* decode(Schema.Unknown, answer.body) }
      }),
    json: (schema, method, url, body) =>
      call(method, url, { body }).pipe(
        Effect.flatMap(success),
        Effect.flatMap((answer) => decode(schema, answer.body)),
      ),
    upload: (schema, url, bytes, mediaType) =>
      call('POST', url, { raw: { bytes, type: mediaType }, manual: true }).pipe(
        Effect.flatMap(success),
        Effect.flatMap((answer) => decode(schema, answer.body)),
        Effect.mapError((error) =>
          error.sizeLimit === undefined
            ? error
            : new ConnectorFailed({
                product,
                reason: 'invalid_response',
                message: 'The upload response exceeded its size cap; its outcome is uncertain.',
                sizeLimit: error.sizeLimit,
              }),
        ),
      ),
    cached: (schema, url) =>
      Effect.gen(function* () {
        const known = etags.get(url)
        const answer = yield* call('GET', url, known === undefined ? {} : { etag: known.etag })
        if (answer.status === 304 && known !== undefined) {
          keep(url, known)
          return yield* decode(schema, known.body)
        }
        const ok = yield* success(answer)
        const etag = ok.headers.get('etag')
        if (etag === null) forget(url)
        else keep(url, { etag, body: ok.body })
        return yield* decode(schema, ok.body)
      }),
    bytes,
    text: (url) => bytes(url, 16 * 1024 * 1024).pipe(Effect.map((body) => new TextDecoder().decode(body))),
    headers: (url) =>
      call('GET', url, {}).pipe(
        Effect.flatMap(success),
        Effect.map((answer) => answer.headers),
      ),
    graphql: (schema, url, query, variables = {}) =>
      Effect.gen(function* () {
        const answer = yield* call('POST', url, { body: { query, variables } })
        // A GraphQL service may say what went wrong in a 400 or a 200 alike.
        const envelope = yield* decode(
          Schema.Struct({ data: Schema.optional(Schema.NullOr(Schema.Unknown)), errors: Schema.optional(Schema.Array(GraphqlError)) }),
          answer.body,
        ).pipe(Effect.catch(() => Effect.flatMap(success(answer), () => Effect.fail(invalid('The answer was not GraphQL')))))
        const first = envelope.errors?.[0]
        if (first !== undefined) {
          const failed = graphqlFailure(product, first, answer.status)
          // A mutation that answered some field may have done that part: never a refusal, its words kept for the log. One whose
          // every field came back null (GitHub's `{ enqueuePullRequest: null }`) did none of it, and is refused as it says.
          if (/\bmutation\b/.test(query) && answeredAny(envelope.data))
            return yield* Effect.fail(invalid(`The mutation returned partial data with errors: ${failed.message}`))
          if (failed.reason === 'rate_limited') {
            const retryAt = retryAtOf(answer.headers, yield* Clock.currentTimeMillis)
            return yield* Effect.fail(
              new ConnectorFailed({
                product,
                reason: failed.reason,
                message: failed.message,
                status: answer.status,
                ...(retryAt === undefined ? {} : { retryAt }),
              }),
            )
          }
          return yield* Effect.fail(failed)
        }
        yield* success(answer)
        return yield* Schema.decodeUnknownEffect(schema)(envelope.data ?? null).pipe(Effect.mapError((error) => invalid(error.message)))
      }),
  }
}
