import { join } from 'node:path'

import { vectors } from '@althar/testing/vectors'
import { Clock, Effect, Exit, Schema } from 'effect'
import { afterAll, expect } from 'vitest'

import * as bitbucketCloud from '../src/codeHosts/bitbucket/bitbucketCloud'
import * as bitbucketDataCenter from '../src/codeHosts/bitbucket/bitbucketDataCenter'
import * as bitbucketRules from '../src/codeHosts/bitbucket/bitbucketRules'
import * as github from '../src/codeHosts/github/github'
import * as githubRules from '../src/codeHosts/github/githubRules'
import * as gitlab from '../src/codeHosts/gitlab/gitlab'
import * as gitlabRules from '../src/codeHosts/gitlab/gitlabRules'
import * as hostReviews from '../src/codeHosts/hostReviews'
import * as credential from '../src/credentials/credential'
import * as signIn from '../src/credentials/signIn'
import * as http from '../src/http/http'
import * as model from '../src/model/model'
import * as links from '../src/products/links'
import * as servers from '../src/products/servers'
import * as serviceApi from '../src/serviceApi/api'
import * as issueDiscussion from '../src/serviceApi/issueDiscussion'
import * as clickup from '../src/trackers/clickup/clickup'
import * as jira from '../src/trackers/jira/jira'
import * as jiraText from '../src/trackers/jira/jiraText'
import * as linear from '../src/trackers/linear/linear'
import * as linearResources from '../src/trackers/linear/linearResources'
import * as trello from '../src/trackers/trello/trello'
import type { CopyMerge, MergeInCopy } from '../src/codeHosts/branchCopy'
import type { Credential } from '../src/credentials/credential'
import type { Fetch } from '../src/http/http'
import type { Hosting } from '../src/model/model'
import { type FakeService, type FakeServiceOptions, makeFakeService as makeFake } from '../src/testing'

/*
 * The adapters, for a test that plays a service to one: each as it is, and all it did kept as a vector in
 * apps/runtime/crates/connectors/tests/vectors/<the test's file>.json, which the Rust adapters must do the same
 * (docs/plans/native/runtime.md, 4c). A case is one adapter as a test made it: every call made of it with its input,
 * each request the call sent, in order, with what it was answered, and what the call answered or failed with. The Rust
 * plays the same answers, and must send the same requests and say the same. A test takes what it calls from `held`
 * rather than from where it is written, and changes nothing else.
 *
 * The vectors are kept on Linux alone, and only by a file run whole: a run of some of its tests would keep a part. A case
 * past `KEPT_WITHIN` isn't kept: it is of how much a text or an answer may hold, which the Rust's own tests say. The fake
 * (`makeFakeService`) is held the same way, with what a test does on it as other people and reads of it.
 */

/** How long a case may be, as the file holds it, to be kept: one that asked a service, one of the fake, and one of a text alone. */
const KEPT_WITHIN = { asked: 200_000, fake: 100_000, alone: 20_000 }

/** What answered a request: a status, its headers and its body, or why nothing did. */
interface Answered {
  readonly status?: number
  readonly headers?: Readonly<Record<string, string>>
  readonly text?: string
  /** A body that isn't text, in base64. */
  readonly bytes?: string
  /** Why its body broke off as it was read. */
  readonly breaks?: string
  /** The network's failure, as `fetch` threw it. */
  readonly failed?: string
  /** It was never answered. */
  readonly never?: true
}

interface Asked {
  /** How long after the call began it was sent, where time went by. */
  readonly after?: number
  readonly method: string
  readonly url: string
  readonly headers: Readonly<Record<string, string>>
  readonly body?: string
  readonly bytes?: string
  readonly redirect?: string
  answered: Answered
}

/** A merge in a copy the call asked for, with what stood in for git said of it. */
interface Merged {
  readonly merge: CopyMerge
  readonly merged: unknown
}

interface Step {
  readonly call: string
  readonly input: Array<unknown>
  /** The time as it began, in milliseconds. */
  readonly now: number
  /** The credentials it was given, each time it asked. */
  readonly credentials: Array<Credential | { readonly failed: unknown }>
  readonly asked: Array<Asked>
  readonly merges: Array<Merged>
}

interface Case {
  readonly name: string
  readonly make: string
  readonly options: Readonly<Record<string, unknown>>
  readonly steps: Array<Step>
  readonly said: Array<unknown>
}

const HERE = process.platform === 'linux'
/** Named whole: a path to the repository's root reads as reading all of it (packages/testing/src/ci/select.ts). */
const VECTORS = join(import.meta.dirname, '../../../apps/runtime/crates/connectors/tests/vectors')

const cases: Array<Case> = []
const names = new Map<string, number>()

const nameNow = (make: string): string => {
  const name = `${expect.getState().currentTestName ?? 'as the file is read'} · ${make}`
  const count = (names.get(name) ?? 0) + 1
  names.set(name, count)
  return count === 1 ? name : `${name} ${count}`
}

/** What a stand-in `fetch` answers a body of its own with, which says nothing of the service. */
const PLAIN_TEXT = 'text/plain;charset=UTF-8'

/** An answer's headers, as the service said them. */
const headersOf = (headers: Headers) => [...headers].filter(([name, value]) => name !== 'content-type' || value !== PLAIN_TEXT)

/** How deep a value may go to be kept: a text made to go deeper is another of how much one may hold. */
const DEEP = 100

/** What a schema reads, in a few words: the fields of a struct, by name, or the kind it is. */
const shapeOf = (ast: { readonly _tag: string; readonly propertySignatures?: ReadonlyArray<{ readonly name: PropertyKey }> }): string =>
  ast.propertySignatures === undefined ? ast._tag : `{${ast.propertySignatures.map(({ name }) => String(name)).join(', ')}}`

/** A value as the vectors hold it: bytes in base64, an error by its fields; what goes too deep as itself, which is never kept. */
const plain = (value: unknown, deep = 0): unknown => {
  if (deep > DEEP) return { $deep: true }
  if (Effect.isEffect(value) && !(value instanceof Error)) return { $asked: false }
  if (Schema.isSchema(value)) return { $schema: shapeOf(value.ast) }
  if (value instanceof Uint8Array) return { $bytes: Buffer.from(value).toString('base64') }
  if (value instanceof Headers) return plain(Object.fromEntries(headersOf(value)), deep)
  if (value instanceof Map) return plain(Object.fromEntries(value), deep)
  if (value instanceof URLSearchParams) return value.toString()
  if (Array.isArray(value)) return value.map((one) => plain(one, deep + 1))
  if (value instanceof Error)
    // Its words are no field that is gone over.
    return '_tag' in value
      ? plain(Object.fromEntries([...Object.entries(value), ['_tag', value._tag], ['message', value.message]]), deep + 1)
      : { $error: String(value) }
  if (typeof value === 'object' && value !== null)
    return Object.fromEntries(
      Object.entries(value).flatMap(([key, one]) => (one === undefined || key === 'cause' ? [] : [[key, plain(one, deep + 1)]])),
    )
  return value
}

/** What an effect ended as: what it gave, what it failed with, or what it died of. */
const ended = (exit: Exit.Exit<unknown, unknown>): unknown => {
  if (Exit.isSuccess(exit)) return { ok: plain(exit.value) ?? null }
  const reason = exit.cause.reasons[0]
  if (reason?._tag === 'Fail') return { failed: plain(reason.error) }
  return { died: reason?._tag === 'Die' ? String(reason.defect) : (reason?._tag ?? 'nothing') }
}

/** An answer kept and given on: read whole here, and handed on as a new one of the same bytes. */
const keptAnswer = async (response: Response): Promise<readonly [Answered, Response]> => {
  const { status } = response
  const headers = Object.fromEntries(headersOf(response.headers))
  const said = { status, ...(Object.keys(headers).length === 0 ? {} : { headers }) }
  let bytes: Uint8Array<ArrayBuffer> | null
  try {
    bytes = response.body === null ? null : new Uint8Array(await response.arrayBuffer())
  } catch (error) {
    const broken = new ReadableStream({ start: (controller) => controller.error(error) })
    return [{ ...said, breaks: String(error) }, new Response(broken, { status, headers: response.headers })]
  }
  const again = new Response(bytes, { status, headers: response.headers })
  if (bytes === null || bytes.length === 0) return [said, again]
  const text = Buffer.from(bytes).toString('utf8')
  const whole = Buffer.from(text).equals(Buffer.from(bytes))
  return [{ ...said, ...(whole ? { text } : { bytes: Buffer.from(bytes).toString('base64') }) }, again]
}

/** One of a case's calls while it runs: what is sent meanwhile is its. */
interface Running {
  readonly step: Step
  readonly clock: Clock.Clock
}

/** The test's time; none of the computer's own, which a test of a real wait goes by and no vector can keep. */
const timeOf = (clock: Clock.Clock) => {
  const now = clock.currentTimeMillisUnsafe()
  return Math.abs(now - Date.now()) < 60_000 ? 0 : now
}

/** What a case is made of, for its calls to be kept in. */
const newCase = (make: string, options: Readonly<Record<string, unknown>>) => {
  const kept: Case = { name: nameNow(make), make, options: plain(options) as Record<string, unknown>, steps: [], said: [] }
  let running: Running | undefined
  const now = (): Running => {
    if (running === undefined) throw new Error(`${kept.name} sent something outside any call`)
    return running
  }

  const fetching =
    (fetch: Fetch): Fetch =>
    async (url, init = {}) => {
      const { step, clock } = now()
      const after = timeOf(clock) - step.now
      const asked: Asked = {
        ...(after === 0 ? {} : { after }),
        method: init.method ?? 'GET',
        url,
        headers: Object.fromEntries(
          Object.entries((init.headers ?? {}) as Record<string, string>).map(([name, value]) => [name.toLowerCase(), value]),
        ),
        ...(typeof init.body === 'string' ? { body: init.body } : {}),
        ...(init.body instanceof Uint8Array ? { bytes: Buffer.from(init.body).toString('base64') } : {}),
        ...(init.redirect === undefined ? {} : { redirect: init.redirect }),
        answered: { never: true },
      }
      step.asked.push(asked)
      try {
        const [answered, response] = await keptAnswer(await fetch(url, init))
        asked.answered = answered
        return response
      } catch (error) {
        asked.answered = { failed: String(error) }
        throw error
      }
    }

  /** The credential as it is asked for, each kept. */
  const credentialed = <E, R>(credential: Effect.Effect<Credential, E, R>) =>
    credential.pipe(
      Effect.tap((given) => Effect.sync(() => now().step.credentials.push(given))),
      Effect.tapError((error) => Effect.sync(() => now().step.credentials.push({ failed: plain(error) }))),
    )

  const merging =
    (merge: MergeInCopy): MergeInCopy =>
    (asked) =>
      merge(asked).pipe(Effect.tap((merged) => Effect.sync(() => now().step.merges.push({ merge: asked, merged }))))

  /**
   * A call that answers at once, or an effect that is kept each time it is run. One made by another call of the case is
   * part of that one.
   */
  const called = (call: string, input: ReadonlyArray<unknown>, answer: (within: (one: unknown) => unknown) => unknown): unknown => {
    if (running !== undefined) return answer((one) => one)
    const step = (now: number): Step => ({ call, input: input.map((one) => plain(one)), now, credentials: [], asked: [], merges: [] })
    /** An effect the call is given, kept in its input as what it ended as once asked. */
    const asking = (one: unknown) =>
      Effect.isEffect(one) && !(one instanceof Error)
        ? Effect.onExit(one as Effect.Effect<unknown, unknown>, (exit) =>
            Effect.sync(() => {
              const at = input.indexOf(one)
              if (running !== undefined && at !== -1) running.step.input[at] = ended(exit)
            }),
          )
        : one
    let answered: unknown
    try {
      answered = answer(asking)
    } catch (error) {
      kept.steps.push(step(0))
      kept.said.push({ died: String(error) })
      throw error
    }
    if (!Effect.isEffect(answered) || answered instanceof Error) {
      // One that answers with more to call (an API made of a connection) is no answer to compare.
      if (typeof answered !== 'function') {
        kept.steps.push(step(0))
        kept.said.push({ ok: plain(answered) ?? null })
      }
      return answered
    }
    const effect = answered as Effect.Effect<unknown, unknown>
    return Clock.clockWith((clock) => {
      if (running !== undefined) return effect
      const began = step(timeOf(clock))
      running = { step: began, clock }
      return Effect.exit(effect).pipe(
        Effect.flatMap((exit) => {
          kept.steps.push(began)
          kept.said.push(ended(exit))
          return exit
        }),
        Effect.ensuring(Effect.sync(() => (running = undefined))),
      )
    })
  }

  if (HERE) cases.push(kept)
  return { fetching, credentialed, merging, called }
}

/** What an adapter is made of, with what a case hears of it in place. */
const heard = <O extends object>(kept: ReturnType<typeof newCase>, options: O): O => {
  const given = { ...options } as Record<string, unknown>
  if (typeof given.fetch === 'function') given.fetch = kept.fetching(given.fetch as Fetch)
  if (Effect.isEffect(given.credential)) given.credential = kept.credentialed(given.credential as Effect.Effect<Credential>)
  // A connection by its `Authorization` alone: sent as a key is, as it is.
  if (Effect.isEffect(given.authorization))
    given.authorization = Effect.map(
      kept.credentialed(Effect.map(given.authorization as Effect.Effect<string>, (token): Credential => ({ kind: 'key', token }))),
      ({ token }) => token,
    )
  if (typeof given.merge === 'function') given.merge = kept.merging(given.merge as MergeInCopy)
  return given as O
}

/** What a test says of a fake by a function that is all in a table, by what it is asked of: the vectors hold the table. */
export const told = <T>(says: Readonly<Record<string, T>>) =>
  Object.assign((of: string | number): T | undefined => says[String(of)], { says })

/** The same, whatever it is asked of. */
export const always = <T>(says: T) => Object.assign((): T => says, { says })

/** Where a push goes, each repository in a folder of its own path within one. */
export const pushedTo = (says: string) => Object.assign((path: ReadonlyArray<string>) => `${says}/${path.join('/')}.git`, { says })

/** Where each branch is where pushes go, by the repository's address and the branch's name. */
export const branches = (says: Readonly<Record<string, string>>) =>
  Object.assign((url: string, branch: string) => says[`${url} ${branch}`] ?? null, { says })

/** What of its options a case keeps: neither the network nor what is asked for on each call, but what a function says in full. */
const optionsOf = (options: object) =>
  Object.fromEntries(
    Object.entries(options).flatMap(([key, value]): ReadonlyArray<readonly [string, unknown]> => {
      if (typeof value === 'function') return 'says' in value ? [[key, value.says]] : []
      return Effect.isEffect(value) ? [] : [[key, value]]
    }),
  )

/** Any function, whose parameters the wrapper below hands on as they came. */
type Called = (...given: ReadonlyArray<never>) => unknown
type Given = ReadonlyArray<unknown>

/** What an adapter or a call is made with, where it is given the network in it. */
const carriesFetch = (one: unknown): one is object => typeof one === 'object' && one !== null && 'fetch' in one

/** What the vectors call the fake. */
const FAKE = 'fake'

/** What a test reads of a fake, which is no call: what it can do, and what was done to it. */
const READS: ReadonlySet<string> = new Set<keyof FakeService>([
  'words',
  'capabilities',
  'releasing',
  'repositoriesMade',
  'merged',
  'updated',
  'changes',
  'reruns',
  'created',
  'issueChanges',
  'branchesUpdated',
  'uploads',
  'reviewsPosted',
  'branchesDeleted',
  'calls',
  'tagsPushed',
  'tagsDeleted',
  'approvals',
  'published',
  'rerunRuns',
])

/** The case each held adapter is kept in, for a call that is made over one. */
const HELD = new WeakMap<object, ReturnType<typeof newCase>>()

/** An input as it was given, without what was left undefined at its end, where a call tells that from null. */
const untilSaid = (input: Given): Given => input.slice(0, input.findLastIndex((one) => one !== undefined) + 1)

/**
 * A maker of adapters, each it makes kept as a case with every call made of it. What it takes before its options is in the
 * case's name for it. Of a fake, what a test reads of it is kept too (`reads`).
 */
const heldMaker = <F extends Called>(name: string, make: F, reads: ReadonlySet<string> = new Set()): F =>
  ((...given: Given) => {
    const before = given.slice(0, -1)
    const options = given.at(-1) as object
    const kept = newCase([name, ...before].join(' '), optionsOf(options))
    const made = (make as unknown as (...given: Given) => object)(...before, heard(kept, options))
    const held = new Proxy(made, {
      get: (target, key, receiver) => {
        const value: unknown = Reflect.get(target, key, receiver)
        if (typeof key !== 'string') return value
        if (typeof value === 'function')
          return (...input: Given) =>
            kept.called(key, reads.size === 0 ? input : untilSaid(input), () =>
              (value as (...input: Given) => unknown).apply(target, [...input]),
            )
        if (reads.has(key)) return kept.called(key, [], () => value)
        return Effect.isEffect(value) ? kept.called(key, [], () => value) : value
      },
    })
    HELD.set(held, kept)
    return held
  }) as unknown as F

/** A call of its own, kept as a case of one. Its input is what it is given, but the network: alone, or in what it is asked with. */
export const heldCall = <F extends Called>(name: string, call: F): F =>
  ((...given: Given) => {
    const kept = newCase(name, {})
    const heardOf = given.map((one) =>
      typeof one === 'function' ? kept.fetching(one as Fetch) : carriesFetch(one) ? heard(kept, one) : one,
    )
    const input = given.filter((one) => typeof one !== 'function').map((one) => (carriesFetch(one) ? optionsOf(one) : one))
    return kept.called(name, input, () => (call as unknown as (...given: Given) => unknown)(...heardOf))
  }) as unknown as F

/** A call made over a held adapter, or the API of one, kept in that one's case with all the adapter sent for it. */
const heldOver = <F extends Called>(name: string, call: F): F =>
  ((...given: Given) => {
    const over = given.find((one) => typeof one === 'object' && one !== null && HELD.has(one)) as object | undefined
    const kept = over === undefined ? newCase(name, {}) : HELD.get(over)!
    const input = given.filter((one) => one !== over || one === undefined)
    return kept.called(name, input, (within) => (call as unknown as (...given: Given) => unknown)(...given.map(within)))
  }) as unknown as F

/** What a host does its own way, each of its functions kept: `hosting <product>` where it stands alone. */
export const heldHosting = (product: string, hosting: Hosting): Hosting => {
  const over = <A extends object>(within: string, one: A): A =>
    Object.fromEntries(
      Object.entries(one).map(([key, value]) => [
        key,
        typeof value === 'function'
          ? heldOver(`${within}.${key}`, value as Called)
          : key === 'calls' || key === 'says'
            ? over(`${within}.${key}`, value as object)
            : value,
      ]),
    ) as A
  return over(`hosting ${product}`, hosting)
}

afterAll(() => {
  const path = expect.getState().testPath
  const filtered = (globalThis as { __vitest_worker__?: { config?: { testNamePattern?: unknown } } }).__vitest_worker__?.config
    ?.testNamePattern
  if (!HERE || path === undefined || filtered !== undefined) return
  const file =
    path
      .split('/')
      .at(-1)
      ?.replace(/\.test\.ts$/, '') ?? 'unnamed'
  const kept = vectors(join(VECTORS, `${file}.json`))
  let count = 0
  for (const { name, make, options, steps, said } of cases) {
    const one = JSON.stringify([steps, said])
    const asked = steps.some((step) => step.asked.length > 0)
    const within = make === FAKE ? KEPT_WITHIN.fake : asked ? KEPT_WITHIN.asked : KEPT_WITHIN.alone
    if (steps.length === 0 || one.length > within || one.includes('"$deep"')) continue
    kept.vector(name, { make, options, steps }, said)
    count += 1
  }
  if (count > 0) kept.kept()
})

export const iso = heldCall('iso', bitbucketCloud.iso)
export const mergesOf = heldCall('mergesOf', bitbucketCloud.mergesOf)
export const slugOf = heldCall('slugOf', bitbucketCloud.slugOf)
export const statusState = heldCall('statusState', bitbucketCloud.statusState)
export const strategyOf = heldCall('strategyOf', bitbucketCloud.strategyOf)
export const accessBitbucketCloud = heldCall('accessBitbucketCloud', bitbucketCloud.accessBitbucketCloud)
export const accessBitbucketDataCenter = heldCall('accessBitbucketDataCenter', bitbucketDataCenter.accessBitbucketDataCenter)
export const cloudRulesOf = heldCall('cloudRulesOf', bitbucketRules.cloudRulesOf)
export const dataCenterRulesOf = heldCall('dataCenterRulesOf', bitbucketRules.dataCenterRulesOf)
export const globTakes = heldCall('globTakes', bitbucketRules.globTakes)
export const checkRunState = heldCall('checkRunState', github.checkRunState)
export const issueSearchOf = heldCall('issueSearchOf', github.issueSearchOf)
export const leftQueueOf = heldCall('leftQueueOf', github.leftQueueOf)
export const searchOf = heldCall('searchOf', github.searchOf)
export const statusesOf = heldCall('statusesOf', github.statusesOf)
export const tail = heldCall('tail', github.tail)
export const classicTokenPage = heldCall('classicTokenPage', github.classicTokenPage)
export const expiryOf = heldCall('expiryOf', github.expiryOf)
export const accessGitHub = heldCall('accessGitHub', github.accessGitHub)
export const mergeRulesOf = heldCall('mergeRulesOf', githubRules.mergeRulesOf)
export const rulesetsOf = heldCall('rulesetsOf', githubRules.rulesetsOf)
export const issueParamsOf = heldCall('issueParamsOf', gitlab.issueParamsOf)
export const issueStatesOf = heldCall('issueStatesOf', gitlab.issueStatesOf)
export const jobState = heldCall('jobState', gitlab.jobState)
export const readyTitle = heldCall('readyTitle', gitlab.readyTitle)
export const verdictOf = heldCall('verdictOf', gitlab.verdictOf)
export const roleOf = heldCall('roleOf', gitlab.roleOf)
export const accessGitLab = heldCall('accessGitLab', gitlab.accessGitLab)
export const gitlabRulesOf = heldCall('gitlabRulesOf', gitlabRules.gitlabRulesOf)
export const reviewCommitMatches = heldCall('reviewCommitMatches', hostReviews.reviewCommitMatches)
export const startDeviceFlow = heldCall('startDeviceFlow', signIn.startDeviceFlow)
export const awaitDeviceFlow = heldCall('awaitDeviceFlow', signIn.awaitDeviceFlow)
export const refreshToken = heldCall('refreshToken', signIn.refreshToken)
export const exchangeCode = heldCall('exchangeCode', signIn.exchangeCode)
export const authorizeUrl = heldCall('authorizeUrl', signIn.authorizeUrl)
export const authorizationOf = heldCall('authorizationOf', credential.authorizationOf)
export const failureOf = heldCall('failureOf', http.failureOf)
export const graphqlFailure = heldCall('graphqlFailure', http.graphqlFailure)
export const messageOf = heldCall('messageOf', http.messageOf)
export const withoutTrailingSlashes = heldCall('withoutTrailingSlashes', http.withoutTrailingSlashes)
export const fromOutside = heldCall('fromOutside', model.fromOutside)
export const filtersOf = heldCall('filtersOf', model.filtersOf)
export const issueMatches = heldCall('issueMatches', model.issueMatches)
export const pageAt = heldCall('pageAt', model.pageAt)
export const splitForCreate = heldCall('splitForCreate', model.splitForCreate)
export const unfindable = heldCall('unfindable', model.unfindable)
export const parseRemote = heldCall('parseRemote', links.parseRemote)
export const parseLink = heldCall('parseLink', links.parseLink)
export const looksLikeJira = heldCall('looksLikeJira', links.looksLikeJira)
export const linksIn = heldCall('linksIn', links.linksIn)
export const newPullRequestLink = heldCall('newPullRequestLink', links.newPullRequestLink)
export const identify = heldCall('identify', servers.identify)
export const jiraCloudSiteOf = heldCall('jiraCloudSiteOf', servers.jiraCloudSiteOf)
export const prepareApi = heldCall('prepareApi', serviceApi.prepareApi)
export const accessClickUp = heldCall('accessClickUp', clickup.accessClickUp)
export const accessJira = heldCall('accessJira', jira.accessJira)
export const siteOf = heldCall('siteOf', jira.siteOf)
export const jiraLabelOf = heldCall('jiraLabelOf', jira.jiraLabelOf)
export const jqlFor = heldCall('jqlFor', jira.jqlFor)
export const levelOf = heldCall('levelOf', jira.levelOf)
export const adfOf = heldCall('adfOf', jiraText.adfOf)
export const markdownOfAdf = heldCall('markdownOfAdf', jiraText.markdownOfAdf)
export const markdownOfWiki = heldCall('markdownOfWiki', jiraText.markdownOfWiki)
export const wikiOf = heldCall('wikiOf', jiraText.wikiOf)
export const filterOf = heldCall('filterOf', linear.filterOf)
export const accessLinear = heldCall('accessLinear', linear.accessLinear)
export const linearResourceRequest = heldCall('linearResourceRequest', linearResources.linearResourceRequest)
export const linearRelationsRequest = heldCall('linearRelationsRequest', linearResources.linearRelationsRequest)
export const linearRelationChange = heldCall('linearRelationChange', linearResources.linearRelationChange)
export const accessTrello = heldCall('accessTrello', trello.accessTrello)
export const madeAt = heldCall('madeAt', trello.madeAt)
export const searchQuery = heldCall('searchQuery', trello.searchQuery)
export const makeGitHub = heldMaker('github', github.makeGitHub)
export const makeGitLab = heldMaker('gitlab', gitlab.makeGitLab)
export const makeBitbucketCloud = heldMaker('bitbucket_cloud', bitbucketCloud.makeBitbucketCloud)
export const makeBitbucketDataCenter = heldMaker('bitbucket_dc', bitbucketDataCenter.makeBitbucketDataCenter)
export const makeLinear = heldMaker('linear', linear.makeLinear)
export const makeJiraCloud = heldMaker('jira_cloud', jira.makeJiraCloud)
export const makeJiraDataCenter = heldMaker('jira_dc', jira.makeJiraDataCenter)
export const makeTrello = heldMaker('trello', trello.makeTrello)
export const makeClickUp = heldMaker('clickup', clickup.makeClickUp)
export const makeServiceApi = heldMaker('serviceApi', serviceApi.makeServiceApi)
export const makeHttp = heldMaker('http', http.makeHttp)

const heldFake = heldMaker(FAKE, makeFake, READS)
/** A fake of a service, with all a test did as other people on it and read of it: the Rust one must say the same. */
export const makeFakeService = (options: FakeServiceOptions = {}): FakeService => heldFake(options)

export const commentOnIssue = heldOver('commentOnIssue', issueDiscussion.commentOnIssue)
export const issueCommentRequest = heldCall('issueCommentRequest', issueDiscussion.issueCommentRequest)
export const readIssueDiscussion = heldOver('readIssueDiscussion', issueDiscussion.readIssueDiscussion)
export const postHostReview = heldOver('postHostReview', hostReviews.postHostReview)

/** Data Center's, whose names are Cloud's too. */
export const dataCenter = {
  makeBitbucketDataCenter,
  mergesOf: heldCall('dataCenter.mergesOf', bitbucketDataCenter.mergesOf),
  strategyOf: heldCall('dataCenter.strategyOf', bitbucketDataCenter.strategyOf),
  atLeast: heldCall('dataCenter.atLeast', bitbucketDataCenter.atLeast),
  buildState: heldCall('dataCenter.buildState', bitbucketDataCenter.buildState),
}
