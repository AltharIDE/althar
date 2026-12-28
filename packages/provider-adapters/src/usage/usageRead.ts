import { join } from 'node:path'

import { type KeychainRead, readClaudeKeychainField, readTokenField, type TokenLocation } from './credentialStore'
import { type AccountUsage, usageSaid } from './usage'
import { allowedEndpoints, type EndpointSource, endpointProblem, type TokenSource, type UsagePair, usagePairs } from './usageSources'

/*
 * The usage read (ADR-062): an account's access token, read in memory for one
 * call to its provider's usage URL on the allowlist, and dropped. The token is
 * a local of one call. It is never written, refreshed, cached, logged, put in
 * a message or sent anywhere but the one URL; what leaves is windows, or a
 * fault in fixed words. This is the only file that imports the credential
 * store, and a test fails if another does.
 */

/** What the person is told when a read fails; fixed words, never the answer or an error from the network. */
export type UsageFault =
  /** The provider refused the sign-in: it has expired, and the agent renews it when it next runs. Althar never does. */
  | 'expired'
  /** The provider answered in another shape, or moved the URL. */
  | 'source_changed'
  /** No answer: no network, a timeout, an error status or being asked to wait. */
  | 'unreachable'
  /** There is no such source for the account, or it isn't allowed. */
  | 'no_source'

export type EndpointRead =
  /** `stale`: these are the last windows, kept in memory while the provider isn't asked again. */
  | { readonly kind: 'usage'; readonly usage: AccountUsage; readonly stale: boolean }
  /** The account has no plan sign-in for this read: it is paid another way (a key), or not signed in this way. */
  | { readonly kind: 'none' }
  | {
      readonly kind: 'fault'
      readonly fault: UsageFault
      readonly message: string
      /** What went wrong in more words than the person is shown, for the log only. */
      readonly detail?: string
      readonly last?: AccountUsage
      /** Where the provider has just asked Althar to wait: its Retry-After as sent, and when Althar asks again (ISO 8601). */
      readonly waiting?: { readonly retryAfter: string | null; readonly until: string }
    }

/** The account a read is for: bound to its agent and provider, so a source is only used for its own pair. */
export interface UsageAccount {
  readonly agent: string
  readonly provider: string
  /** The account's home folder. */
  readonly home: string
  /** Whether the account names its home (its variable set), rather than the agent's usual folder: Claude's keychain item differs by it. */
  readonly named: boolean
  /** The agent's version as its CLI says it, for a client name that carries one. */
  readonly agentVersion?: string
}

type Fetch = (
  url: string,
  init: { method: 'GET'; headers: Record<string, string>; redirect: 'manual'; signal: AbortSignal },
) => Promise<{
  readonly status: number
  readonly headers?: { readonly get: (name: string) => string | null }
  readonly json: () => Promise<unknown>
}>

/**
 * What a reader is built from. The production reader (`usageReader`) takes
 * none of it from a caller: the registry, the allowlist and the credential
 * store are fixed. Only tests build another, from this file directly; the
 * package does not export `buildUsageReader`.
 */
export interface UsagePolicy {
  readonly pairs?: ReadonlyArray<UsagePair>
  readonly allowed?: ReadonlyArray<{ readonly host: string; readonly path: string; readonly search?: string }>
  readonly fetch?: Fetch
  readonly readFile?: (home: string, location: TokenLocation) => Promise<string | null>
  readonly keychain?: KeychainRead
  /** In ms. */
  readonly timeout?: number
}

/** At most one call per account this often, unless its source says longer; the longest wait after being asked to. */
export const MIN_INTERVAL = 60_000
export const MAX_BACKOFF = 24 * 60 * 60_000

const fault = (kind: UsageFault, message: string, last?: AccountUsage, detail?: string): Extract<EndpointRead, { kind: 'fault' }> => ({
  kind: 'fault',
  fault: kind,
  message,
  ...(detail === undefined ? {} : { detail }),
  ...(last === undefined ? {} : { last }),
})

/** How long a 429 asks Althar to wait, from its Retry-After (seconds, or a date); undefined where it doesn't say. */
const retryAfter = (value: string | null | undefined, now: number): number | undefined => {
  if (value === null || value === undefined || value.trim() === '') return undefined
  const seconds = Number(value)
  if (Number.isFinite(seconds)) return Math.max(0, seconds * 1000)
  const at = Date.parse(value)
  return Number.isNaN(at) ? undefined : Math.max(0, at - now)
}

export interface UsageReader {
  /**
   * One account's windows from the registry's source `sourceId`, which must
   * be one of the sources of the account's own (agent, provider) plan pair,
   * at the time `now` gives: the caller's clock (Effect's, in the runtime).
   * After a limit error, bypass a successful cached reading; failures and provider backoff still wait.
   */
  readonly read: (sourceId: string, account: UsageAccount, now: () => Date, afterLimit?: boolean) => Promise<EndpointRead>
  /**
   * Drops what it remembers of a home, as its account signed out or signed in again: the next read asks afresh, and one
   * under way leaves nothing behind. A wait a provider asked for goes too, as it was the sign-in before's.
   */
  readonly forget: (home: string) => void
}

/** A reader with its own memory of when each account was last asked and what it said (windows only, never a token). */
export const buildUsageReader = (policy: UsagePolicy = {}): UsageReader => {
  const pairs = policy.pairs ?? usagePairs
  const fetcher: Fetch = policy.fetch ?? ((url, init) => fetch(url, init))
  const readFile = policy.readFile ?? readTokenField
  const allowed = policy.allowed ?? allowedEndpoints
  const timeout = policy.timeout ?? 10_000
  /** `said`: what the last read said where it read no windows, said again while the account isn't asked. */
  type Memory = { usage?: AccountUsage; notBefore: number; strikes: number; said?: EndpointRead }
  const memory = new Map<string, Memory>()
  /** A read under way for an account: a second asker gets its answer, not a second call. */
  const inflight = new Map<string, Promise<EndpointRead>>()
  const keyOf = (sourceId: string, home: string) => `${sourceId}\n${join(home)}`

  /** A string of the account's own sign-in, from where its agent keeps it. */
  const stringOf = (token: TokenSource, account: UsageAccount, path?: TokenLocation['path']) =>
    token.kind === 'file'
      ? readFile(account.home, path === undefined ? token.location : { file: token.location.file, path })
      : // Claude Code's: its keychain item for the home on a Mac, else the file in it.
        readClaudeKeychainField(account.named ? account.home : undefined, path ?? token.path, policy.keychain).then(
          (found) => found ?? readFile(account.home, { file: '.credentials.json', path: path ?? token.path }),
        )

  const run = async (
    source: EndpointSource,
    account: UsageAccount,
    key: string,
    now: () => Date,
    afterLimit: boolean,
  ): Promise<EndpointRead> => {
    const before = memory.get(key)
    const at = now().getTime()
    // Within the interval, or waiting as the provider asked: the last windows, or what the last read said, not another call.
    if (
      before !== undefined &&
      at < before.notBefore &&
      !(afterLimit && before.usage !== undefined && before.strikes === 0 && before.said === undefined)
    ) {
      // During a provider-requested wait the last windows are shown. Other failures stay visible until a fresh read.
      if (before.strikes === 0 && before.said !== undefined) return before.said
      return before.usage !== undefined
        ? { kind: 'usage', usage: before.usage, stale: true }
        : (before.said ?? fault('unreachable', usageSaid.rateLimited))
    }

    const every = source.every ?? MIN_INTERVAL
    // The interval is taken before anything is awaited, so no second read can start inside it.
    const taken: { patch?: Memory } = {}
    // Forgotten meanwhile (`forget`), what this read says is the sign-in before's: not remembered.
    const remember = (patch: Memory) => {
      if (taken.patch !== undefined && memory.get(key) !== taken.patch) return
      taken.patch = patch
      memory.set(key, patch)
    }
    remember({ ...(before?.usage === undefined ? {} : { usage: before.usage }), notBefore: at + every, strikes: before?.strikes ?? 0 })
    const failed = (kind: UsageFault, message: string, strikes = 0, wait = every) => {
      const said = fault(kind, message, before?.usage)
      // What it said, as it said it: a read failed for another reason isn't shown as a wait the provider asked for.
      remember({
        ...(before?.usage === undefined ? {} : { usage: before.usage }),
        notBefore: at + wait,
        strikes,
        said,
      })
      return said
    }

    // The token lives in this call only.
    let token = await stringOf(source.token, account)
    if (token === null) {
      remember({ notBefore: at + every, strikes: 0, said: { kind: 'none' } })
      return { kind: 'none' }
    }
    const headers: Record<string, string> = { Accept: 'application/json', ...source.headers }
    for (const named of source.accountHeaders ?? []) {
      const value = await stringOf(source.token, account, named.path)
      if (value !== null) headers[named.header] = value
    }
    if (source.userAgent !== undefined) headers['User-Agent'] = source.userAgent(account.agentVersion)
    let answer: Awaited<ReturnType<Fetch>>
    try {
      answer = await fetcher(new URL(source.url).href, {
        method: 'GET',
        headers: { ...headers, Authorization: `Bearer ${token}` },
        // Never to another host.
        redirect: 'manual',
        signal: AbortSignal.timeout(timeout),
      })
    } catch {
      return failed('unreachable', usageSaid.noReply)
    } finally {
      token = null
    }

    const status = answer.status
    if (status === 401 || status === 403) return failed('expired', 'Sign-in expired.')
    if (status === 429) {
      const strikes = (before?.strikes ?? 0) + 1
      const header = answer.headers?.get('retry-after') ?? null
      const wait = Math.min(MAX_BACKOFF, Math.max(every, retryAfter(header, at) ?? Math.min(15 * 60_000, MIN_INTERVAL * 2 ** strikes)))
      return {
        ...failed('unreachable', usageSaid.rateLimited, strikes, wait),
        waiting: { retryAfter: header, until: new Date(at + wait).toISOString() },
      }
    }
    if (status >= 300 && status < 400) return failed('source_changed', usageSaid.unknown)
    if (status < 200 || status >= 300) return failed('unreachable', usageSaid.providerError)

    try {
      const windows = source.parse(await answer.json(), now())
      // Stamped when it was asked, not when it came: what a session said on its way here may be the newer, and stays so each time this is given again.
      const usage: AccountUsage = { windows, source: 'endpoint', observedAt: new Date(at).toISOString() }
      remember({ usage, notBefore: at + every, strikes: 0 })
      return { kind: 'usage', usage, stale: false }
    } catch {
      return failed('source_changed', usageSaid.unknown)
    }
  }

  const read: UsageReader['read'] = async (sourceId, account, now, afterLimit = false) => {
    // The source is the registry's, for this account's own pair: a caller names it, and cannot supply one.
    const source = pairs
      .filter((pair) => pair.agent === account.agent && pair.provider === account.provider && pair.pays === 'plan')
      .flatMap((pair) => pair.sources)
      .find((candidate): candidate is EndpointSource => candidate.kind === 'endpoint' && candidate.id === sourceId)
    if (source === undefined) return fault('no_source', usageSaid.unknown, undefined, 'This account has no such usage source.')
    const refused = endpointProblem(source, allowed)
    if (refused !== null) return fault('no_source', usageSaid.unknown, undefined, `The usage source is not allowed: ${refused}.`)
    const key = keyOf(source.id, account.home)
    const going = inflight.get(key)
    if (going !== undefined) return going
    const started = run(source, account, key, now, afterLimit).finally(() => {
      if (inflight.get(key) === started) inflight.delete(key)
    })
    inflight.set(key, started)
    return started
  }
  const forget: UsageReader['forget'] = (home) => {
    for (const source of pairs.flatMap((pair) => pair.sources)) {
      if (source.kind !== 'endpoint') continue
      memory.delete(keyOf(source.id, home))
      inflight.delete(keyOf(source.id, home))
    }
  }
  return { read, forget }
}

/** The reader the package uses: the registry's sources, the fixed allowlist, and one memory shared by every caller. */
export const usageReader: UsageReader = buildUsageReader()
