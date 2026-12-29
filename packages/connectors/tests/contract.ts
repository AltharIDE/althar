import { readFileSync } from 'node:fs'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import type { ChangeRequest, CodeHost, Tracker } from '../src/model/model'
import type { ConnectorFailed } from '../src/http/errors'

/*
 * The models' contracts (docs/architecture/06), written once as data
 * (contract.json) and run against the fake and every adapter in CI, here and
 * in the Rust (apps/runtime/crates/connectors/tests/connectors/contract.rs),
 * and against real accounts on demand. A code host opens a change from a
 * branch the subject prepares, finds it again rather than opening a second,
 * reads it back, marks it ready, and hears a reply; where it takes reviews,
 * reads it as a change to review and posts one on it. A tracker reads an
 * issue it is given, lists the account's, and comments.
 *
 * A contract is its tests by name, each a list of steps done in order. A step
 * calls the connector (`call`), asks the subject to act as someone else
 * (`do`), keeps a value (`let`), finds one in a list (`find`), goes through a
 * list (`each`) or is steps of its own (`steps`, with those of `finally` done
 * after them whatever they came to). Its answer is `{it}`, and is kept under
 * the name in `as`. In any text, `{name.field}` is what was kept, whole where
 * it is all the text says; an object spreads one with `...`. `when` says what
 * a step waits on, `fails` what a call fails with, and `expect` and `check`
 * what holds after it, each `[value, how, what, why]` with a `how` of HOWS.
 */

type Json = unknown
/** What must hold: a value, how it is compared, what with, and why, for a person whose adapter fails it. */
type Check = readonly [value: Json, how: string, what?: Json, why?: string]

export interface ContractStep {
  readonly says?: string
  readonly when?: ReadonlyArray<Check>
  readonly call?: string
  readonly do?: string
  readonly with?: ReadonlyArray<Json>
  readonly let?: Json
  readonly find?: Json
  readonly where?: readonly [field: string, how: string, what: Json]
  readonly each?: Json
  readonly steps?: ReadonlyArray<ContractStep>
  readonly finally?: ReadonlyArray<ContractStep>
  readonly as?: string
  readonly fails?: { readonly reason?: string; readonly says?: ReadonlyArray<string> }
  readonly expect?: ReadonlyArray<Check>
  readonly check?: ReadonlyArray<Check>
}

type Contract = 'host' | 'merging' | 'releasing' | 'tracker'

const contracts = JSON.parse(readFileSync(join(import.meta.dirname, 'contract.json'), 'utf8')) as Readonly<
  Record<Contract, Readonly<Record<string, ReadonlyArray<ContractStep>>>>
>

const isObject = (value: unknown): value is Readonly<Record<string, unknown>> => typeof value === 'object' && value !== null

/** Whether one is the other: nothing at all is null, in an object as by itself. */
const same = (one: unknown, other: unknown): boolean => {
  if (Array.isArray(one) && Array.isArray(other)) return one.length === other.length && one.every((each, at) => same(each, other[at]))
  if (isObject(one) && isObject(other) && Array.isArray(one) === Array.isArray(other))
    return [...new Set([...Object.keys(one), ...Object.keys(other)])].every((key) => same(one[key], other[key]))
  return (one ?? null) === (other ?? null)
}

/** Whether an entry of a list is the one meant: the value itself, or an object with the fields given. */
const like = (one: unknown, wanted: unknown): boolean =>
  isObject(wanted) && isObject(one) ? Object.entries(wanted).every(([key, value]) => same(one[key], value)) : same(one, wanted)

const lower = (value: unknown): unknown =>
  typeof value === 'string' ? value.toLowerCase() : Array.isArray(value) ? value.map(lower) : value

const listed = (value: unknown): ReadonlyArray<unknown> => (Array.isArray(value) ? value : [])

/** How a value is compared, by its words in the data. */
const HOWS: Readonly<Record<string, (value: unknown, what: unknown) => boolean>> = {
  is: same,
  'is not': (value, what) => !same(value, what),
  'is, in any case': (value, what) => same(lower(value), lower(what)),
  'is one of': (value, what) => listed(what).some((one) => same(value, one)),
  'is a list': (value) => Array.isArray(value),
  'is from': (value, what) => String(value) >= String(what),
  filled: (value) => (typeof value === 'string' || Array.isArray(value)) && value.length > 0,
  holds: (value, what) => listed(value).length === what,
  says: (value, what) => typeof value === 'string' && typeof what === 'string' && value.includes(what),
  starts: (value, what) => typeof value === 'string' && typeof what === 'string' && value.startsWith(what),
  has: (value, what) => listed(value).some((one) => like(one, what)),
  'has no': (value, what) => Array.isArray(value) && !value.some((one) => like(one, what)),
  'has one': (value, what) => listed(value).filter((one) => like(one, what)).length === 1,
  'has first, if at all': (value, what) => listed(value).findIndex((one) => like(one, what)) <= 0,
}

const holds = (value: unknown, how: string, what: unknown): boolean => {
  const compared = HOWS[how]
  if (compared === undefined) throw new Error(`The contract compares nothing by "${how}"`)
  return compared(value, what)
}

/** What a subject does beside the calls: acting as CI or another person, or giving a name. */
type Does = Readonly<Record<string, (...given: ReadonlyArray<never>) => Effect.Effect<unknown, unknown>>>

/** One test of a contract as it runs: what it has kept so far, over the connector and what the subject does. */
const running = (connector: object, does: Does, given: Readonly<Record<string, unknown>>) => {
  const kept: Record<string, unknown> = { ...given, host: connector }

  /** What is at a path of what was kept: `last` is a list's last, and what isn't there is undefined. */
  const at = (path: string): unknown =>
    path
      .split('.')
      .reduce<unknown>(
        (within, key) =>
          Array.isArray(within) && key === 'last'
            ? within.at(-1)
            : isObject(within) || Array.isArray(within)
              ? Reflect.get(within, key)
              : undefined,
        kept,
      )

  const filled = (value: Json): unknown => {
    if (typeof value === 'string') {
      const whole = /^\{([\w.]+)\}$/.exec(value)?.[1]
      return whole === undefined ? value.replaceAll(/\{([\w.]+)\}/g, (_, path: string) => String(at(path))) : at(whole)
    }
    if (Array.isArray(value)) return value.map(filled)
    if (!isObject(value)) return value
    if (typeof value.$bytes === 'string') return new Uint8Array(Buffer.from(value.$bytes, 'base64'))
    return Object.fromEntries(
      Object.entries(value).flatMap(([key, one]): ReadonlyArray<readonly [string, unknown]> => {
        const said = filled(one)
        if (key === '...') return isObject(said) ? Object.entries(said) : []
        return said === undefined ? [] : [[key, said]]
      }),
    )
  }

  const checked = (checks: ReadonlyArray<Check> = []) => {
    for (const [value, how, what, why] of checks) {
      const [found, wanted] = [filled(value), filled(what)]
      if (!holds(found, how, wanted))
        assert.fail(
          `${String(value)} ${how} ${JSON.stringify(wanted) ?? ''}${why === undefined ? '' : ` (${why})`}: ${JSON.stringify(found)}`,
        )
    }
  }

  const called = (name: string, given: ReadonlyArray<unknown>) => {
    const call = Reflect.get(connector, name) as unknown
    const answer = typeof call === 'function' ? (Reflect.apply(call, connector, [...given]) as unknown) : call
    if (!Effect.isEffect(answer)) throw new Error(`The connector has no call "${name}"`)
    return answer as Effect.Effect<unknown, ConnectorFailed>
  }

  const acted = (name: string, given: ReadonlyArray<unknown>) => {
    const act = does[name]
    if (act === undefined) throw new Error(`The subject does nothing called "${name}"`)
    return act(...(given as ReadonlyArray<never>))
  }

  const all = (steps: ReadonlyArray<ContractStep>): Effect.Effect<void, unknown> => Effect.forEach(steps, step, { discard: true })

  const step = (one: ContractStep): Effect.Effect<void, unknown> =>
    Effect.gen(function* () {
      if (one.when !== undefined && !one.when.every(([value, how, what]) => holds(filled(value), how, filled(what)))) return
      const given = (one.with ?? []).map(filled)
      if (one.call !== undefined && one.fails !== undefined) {
        const failed = yield* Effect.flip(called(one.call, given))
        if (one.fails.reason !== undefined) assert.strictEqual(failed.reason, one.fails.reason, failed.message)
        for (const said of one.fails.says ?? []) assert.include(failed.message, String(filled(said)))
        return
      }
      if (one.call !== undefined) kept.it = yield* called(one.call, given)
      else if (one.do !== undefined) kept.it = yield* acted(one.do, given)
      else if (one.find !== undefined && one.where !== undefined) {
        const [field, how, what] = one.where
        kept.it = listed(filled(one.find)).find((each) => isObject(each) && holds(each[field], how, filled(what)))
        assert.isDefined(kept.it, `one of ${JSON.stringify(one.find)} has a ${field} that ${how} ${JSON.stringify(filled(what))}`)
      } else if ('let' in one) kept.it = filled(one.let)
      else if (one.each !== undefined) {
        for (const each of listed(filled(one.each))) {
          kept[one.as ?? 'it'] = each
          yield* all(one.steps ?? [])
        }
        return
      } else if (one.steps !== undefined) {
        yield* all(one.steps).pipe(Effect.ensuring(Effect.ignore(all(one.finally ?? []))))
      }
      if (one.as !== undefined) kept[one.as] = kept.it
      checked(one.expect)
      checked(one.check)
    })

  return all
}

/** What every subject says: its name, and whether it is a real service, waited for by the real clock. */
interface Subject {
  readonly name: string
  readonly live?: boolean
}

/** Runs a contract's tests on a subject, each from nothing but what it is given. */
const run = (
  contract: Contract,
  { name, live = false }: Subject,
  connector: object,
  does: Does,
  given: Readonly<Record<string, unknown>>,
) =>
  describe(name, () => {
    const test = live ? it.live : it.effect
    for (const [says, steps] of Object.entries(contracts[contract])) test(says, () => running(connector, does, given)(steps))
  })

export interface HostSubject extends Subject {
  readonly host: CodeHost
  /** A repository the account can push to and open changes on. */
  readonly path: ReadonlyArray<string>
  /** Prepares a branch with a commit the default branch hasn't, and gives its name. */
  readonly branch: Effect.Effect<string, unknown>
  /** Closes what the contract opened, on a real service. */
  readonly cleanup?: (change: ChangeRequest) => Effect.Effect<void, unknown>
}

export const hostContract = ({ name, live = false, host, path, branch, cleanup = () => Effect.void }: HostSubject) =>
  run('host', { name: `${name}, as a code host`, live }, host, { branch: () => branch, cleanup }, { path })

export interface MergeSubject extends Subject {
  readonly host: CodeHost
  /** A repository the account can merge into. */
  readonly path: ReadonlyArray<string>
  /** Opens a change into the default branch, ready to merge, and gives its number. */
  readonly ready: Effect.Effect<number, unknown>
}

/*
 * Merging, as the coordinator's merge line asks a host (ADR-081): how a
 * branch merges there, where it is, whether a change has its head, and a
 * merge only at the head it was given: through the host's queue or train,
 * with auto-merge, or plainly, and taken out of a queue again. Each host's
 * fake runs these in CI; a real account's, when the person proves that host.
 */
export const mergeContract = ({ name, live = false, host, path, ready }: MergeSubject) =>
  run('merging', { name: `${name}, merging`, live }, host, { ready: () => ready }, { path })

/**
 * What CI and people do on the host around a release, for the release
 * contract: on a fake, its controls; on a real service, a scratch
 * repository's own CI. Never run on a repository whose tags and releases
 * reach anyone: it pushes tags and publishes.
 */
export interface ReleaseSubject extends Subject {
  readonly host: CodeHost
  /** A scratch repository the account can push tags to. */
  readonly path: ReadonlyArray<string>
  /** A commit there that isn't the default branch's head, to move a tag to. */
  readonly otherCommit: string
  /** A tag name not used before. */
  readonly tagName: Effect.Effect<string>
  /** CI starts a run on the tag that waits on two gates: `release`, which the account may give, and `production`, which it may not. */
  readonly startRun: (tag: string) => Effect.Effect<void, unknown>
  /** CI drafts the tag's release, where the host drafts them. */
  readonly draft: (tag: string) => Effect.Effect<void, unknown>
  /** CI starts a run on the tag that has failed. */
  readonly failedRun: (tag: string) => Effect.Effect<void, unknown>
}

export const releaseContract = ({ name, live = false, host, path, otherCommit, tagName, startRun, draft, failedRun }: ReleaseSubject) =>
  run(
    'releasing',
    { name: `${name}, releasing`, live },
    host,
    { tagName: () => tagName, startRun, draft, failedRun },
    { path, otherCommit },
  )

export interface TrackerSubject extends Subject {
  readonly tracker: Tracker
  /** An issue the account can read and comment on. */
  readonly ref: string
}

export const trackerContract = ({ name, live = false, tracker, ref }: TrackerSubject) =>
  run('tracker', { name: `${name}, as a tracker`, live }, tracker, {}, { ref })
