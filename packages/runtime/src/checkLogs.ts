import { type Check, type CodeHost, type ConnectorFailed, products, type Repository } from '@althar/connectors'
import { stripVTControlCharacters } from 'node:util'
import { Effect } from 'effect'

import { failingOnBase, listed, passingOnBase, queueMainLine, type QueueDetail } from './pullRequestWords'

/*
 * A failed check's log, as Althar reads it for the thread's card and for
 * the lead: its end, or all of it, or, where there is none to read, why in
 * plain words, with what the check reported of itself instead. Never
 * nothing: a log that can't be read says so.
 */

export interface LogRead {
  readonly name: string
  /** The check's page, on its host or its CI service's. */
  readonly url: string | null
  /** Its log, its end or all of it as asked; null where there is none to read. */
  readonly log: string | null
  /** Why there is no log, in plain words: "GitHub refused (401): Bad credentials". Null where there is one. */
  readonly missing: string | null
  /** What a check with no log reported of itself, where it said more than its summary. */
  readonly report: string | null
  /** Whether its host keeps a log of it at all: one it keeps failed to be read. */
  readonly kept: boolean
  /** Whether reading it again may go otherwise: its host was out of reach or busy, rather than refusing. */
  readonly passing: boolean
}

/** The host's own words after its status, where it said more than the status: ": Bad credentials". */
const saidOf = (error: ConnectorFailed) => (error.message === '' || error.message === String(error.status) ? '' : `: ${error.message}`)

/** Why a log the host keeps couldn't be read, in plain words. */
export const whyUnread = (host: string, error: ConnectorFailed): string => {
  if (error.sizeLimit !== undefined) return `Log exceeds the ${error.sizeLimit / (1024 * 1024)} MiB size cap; use the check URL`
  const status = error.status === undefined ? '' : ` (${error.status})`
  switch (error.reason) {
    // Only a sign-in a second look bore out as no good reaches here (Connections' `guarded`).
    case 'unauthorized':
      return `${host} refused${status}${saidOf(error)}. Its connection needs signing in again`
    case 'forbidden':
      return `${host} refused${status}${saidOf(error)}. Its sign-in may not be allowed to read logs`
    case 'not_found':
      return `${host} no longer has it${status}${saidOf(error)}. Logs are kept for a while, then deleted`
    case 'rate_limited':
      return `${host}'s rate limit was reached${error.retryAt === undefined ? '' : `, until ${error.retryAt}`}`
    case 'unreachable':
      return `${host} didn't answer${saidOf(error)}`
    // As the storage a log is sent to refuses its signed address.
    case 'rejected':
      return `${host} refused it${status}${saidOf(error)}`
    case 'invalid_response':
      return `${host} answered with something Althar couldn't read${status}${saidOf(error)}`
  }
}

/** The host's name, as people say it: GitHub, GitLab. */
export const hostName = (host: Pick<CodeHost, 'product'>) => products[host.product].name

/** A failed queue/check/branch lookup, without a log-specific explanation for an unrelated API call. */
const lookupFailure = (host: CodeHost, error: ConnectorFailed) =>
  `${hostName(host)} (${error.reason}${error.status === undefined ? '' : `, ${error.status}`}): ${error.message}${error.retryAt === undefined ? '' : `; retry after ${error.retryAt}`}`

/**
 * A failed check's log, its end or with `whole` all of it, or why there is
 * none: the host refused it, no longer keeps it, or keeps no log of a check
 * another CI service ran, whose own report is read instead.
 */
export const readLog = (host: CodeHost, repository: Repository, check: Check, whole = false): Effect.Effect<LogRead> => {
  const read = { name: check.name, url: check.url }
  const name = hostName(host)
  return host.checkLog(repository, check, whole).pipe(
    Effect.flatMap((log) =>
      log !== null
        ? Effect.succeed<LogRead>({ ...read, log, missing: null, report: null, kept: true, passing: false })
        : Effect.map(
            (host.checkReport?.(repository, check) ?? Effect.succeed(null)).pipe(Effect.orElseSucceed(() => null)),
            (report): LogRead => ({
              ...read,
              log: null,
              missing: `${name} keeps no log of it that Althar can read`,
              report,
              kept: false,
              passing: false,
            }),
          ),
    ),
    Effect.catch((error) =>
      Effect.succeed<LogRead>({
        ...read,
        log: null,
        missing: whyUnread(name, error),
        report: null,
        kept: true,
        passing: error.reason === 'unreachable' || error.reason === 'rate_limited',
      }),
    ),
  )
}

/** How many failed checks' logs are read for a lead, or for the coordinator, at once: the rest it reads with read_check_log. */
export const LOGS_TO_LEAD = 2

/** What is said of the failed jobs of a queue build whose logs weren't read: how many, and how to read one. */
export const unreadJobs = (more: number) =>
  `${more === 1 ? 'One more job' : `${more} more jobs`} failed, whose ${more === 1 ? "log isn't" : "logs aren't"} given here: read_check_log (queue: true) reads one.`

/** How many lines of a check's log `read_check_log` gives at a time. */
const LOG_PAGE = 300

/**
 * A page of a check's whole log, as `read_check_log` gives it (ADR-041):
 * from the line asked for, or its last page without one, with where the
 * pages before and after start. Never more than a page at once.
 */
export const logPage = (log: string, fromLine: number | null | undefined, name: string, on: string): string => {
  const lines = log.trimEnd().split('\n')
  const from = Math.min(Math.max(1, Math.floor(fromLine ?? lines.length - LOG_PAGE + 1)), lines.length)
  const to = Math.min(lines.length, from + LOG_PAGE - 1)
  const around = [
    ...(from > 1 ? [`from_line ${Math.max(1, from - LOG_PAGE)} reads the page before`] : []),
    ...(to < lines.length ? [`from_line ${to + 1} reads on`] : []),
  ]
  return [
    `Lines ${from} to ${to} of ${lines.length} of ${name}'s log on ${on}${around.length === 0 ? '' : `; ${around.join(', ')}`}:`,
    '```',
    lines.slice(from - 1, to).join('\n'),
    '```',
  ].join('\n')
}

/** What the lead is told of a log it was given, or of one it couldn't be: why, and where to look instead. */
export const logForLead = (read: LogRead): string => {
  if (read.log !== null) return `The end of ${read.name}'s log:\n\`\`\`\n${read.log}\n\`\`\``
  const page = read.url === null ? '' : ` Its page: ${read.url}`
  const again = !read.kept
    ? ''
    : read.passing
      ? ' read_check_log may read it in a while.'
      : ' Reading it again with read_check_log would fail the same way: work from what is here, or reproduce the check locally.'
  const report = read.report === null ? '' : `\nWhat it reported of itself:\n\`\`\`\n${read.report}\n\`\`\``
  return `Althar couldn't read ${read.name}'s log: ${read.missing ?? 'its host keeps none'}.${again}${page}${report}`
}

/** How many of a queue build's failed jobs have their annotations read for the tests they failed. */
const TESTS_FROM_JOBS = 6

/** The tests a job's annotations name as failing: a runner's failure annotation is titled by its test (Vitest's "file > test"). */
export const testsAnnotated = (annotations: ReadonlyArray<{ readonly title?: string; readonly level?: string }>) => [
  ...new Set(
    annotations.flatMap((annotation) =>
      annotation.level === 'failure' && annotation.title !== undefined && annotation.title.trim() !== '' ? [annotation.title.trim()] : [],
    ),
  ),
]

/**
 * The tests a log names as failing, its terminal colours and timestamps aside: Vitest's "FAIL  file > test", bun's "(fail) test" and Playwright's "✘ … › file › test". Each once, in the order the log has them.
 */
export const testsInLog = (log: string): ReadonlyArray<string> => {
  const found = stripVTControlCharacters(log)
    .split('\n')
    .flatMap((raw) => {
      const line = raw.replace(/^\d{4}-\d\d-\d\dT[\d:.]+Z\s*/, '').trim()
      // A project's label before the file, "|name|" or, its colours gone, "name", is passed over.
      const vitest = /^(?:×|✗|FAIL)\s+(?:.*?\s)?(\S+ > .+?)(?:\s+\d+(?:\.\d+)?m?s)?$/.exec(line)
      if (vitest?.[1] !== undefined) return [vitest[1]]
      const bun = /^\(fail\)\s+(.+?)(?:\s+\[\d+(?:\.\d+)?m?s\])?$/.exec(line)
      if (bun?.[1] !== undefined) return [bun[1]]
      const playwright = /^✘\s+\d+\s+(?:\[[^\]]+\]\s+›\s+)?(.+? › .+?)(?:\s+\(\d+(?:\.\d+)?m?s\))?$/.exec(line)
      return playwright?.[1] === undefined ? [] : [playwright[1]]
    })
  return [...new Set(found)]
}

/**
 * What the queue's build failed: its jobs on its merge-group commit, the ends
 * of a few of their logs (LOGS_TO_LEAD) and how many more failed, and the
 * repository's default branch at its latest commit on the same jobs (not the
 * pull request's target). A failed lookup retains its exact reason; it never
 * turns into an empty or successful check listing.
 */
export const queueDetailOf = (host: CodeHost, repository: Repository, queueSha: string | null | undefined, unread?: string | null) =>
  Effect.gen(function* () {
    const base = repository.defaultBranch
    const unavailable = (why: string): QueueDetail => ({ queueSha: queueSha ?? null, failing: [], logs: [why], main: null, jobs: [] })
    if (queueSha == null) return unavailable(unread ?? "The host didn't identify the merge-queue build, so its failed jobs can't be read.")
    const built = yield* host.checks(repository, queueSha, { strict: true }).pipe(
      Effect.map((checks) => ({ checks, error: null })),
      Effect.catch((error) =>
        Effect.succeed({
          checks: [] as ReadonlyArray<Check>,
          error: `Couldn't read the queue build's checks: ${lookupFailure(host, error)}.`,
        }),
      ),
    )
    if (built.error !== null) return unavailable(built.error)
    const failed = built.checks.filter((check) => check.state === 'failed')
    const failing = failed.map((check) => check.name)
    // The tests each failed job names as failing, as its runner annotated them.
    const testsOf = (checks: ReadonlyArray<Check>) =>
      Effect.forEach(
        checks.slice(0, TESTS_FROM_JOBS),
        (check) =>
          (host.checkAnnotations?.(repository, check) ?? Effect.succeed([])).pipe(
            Effect.map(testsAnnotated),
            Effect.orElseSucceed(() => [] as ReadonlyArray<string>),
          ),
        { concurrency: LOGS_TO_LEAD },
      ).pipe(Effect.map((tests) => new Map(checks.slice(0, TESTS_FROM_JOBS).map((check, index) => [check, tests[index] ?? []]))))
    const annotated = yield* testsOf(failed)
    const compared = yield* host.branchHead(repository, base).pipe(
      Effect.flatMap((tip) =>
        host.checks(repository, tip, { strict: true }).pipe(
          Effect.flatMap((checks) =>
            Effect.map(testsOf(checks.filter((check) => check.state === 'failed')), (onBase) => ({
              main: queueMainLine(`${base} (${tip.slice(0, 7)})`, failing, checks),
              onBaseToo: failingOnBase(failing, checks),
              passedOnBase: passingOnBase(failing, checks),
              baseTests: new Set([...onBase.values()].flat()),
            })),
          ),
        ),
      ),
      Effect.catch((error) =>
        Effect.succeed({
          main: `Couldn't compare with ${base}'s latest commit: ${lookupFailure(host, error)}.`,
          onBaseToo: [] as ReadonlyArray<string>,
          passedOnBase: [] as ReadonlyArray<string>,
          baseTests: new Set<string>(),
        }),
      ),
    )
    // A job's failing tests all failing on the default branch too, under whatever name its own CI gives the job there, the
    // failure is the branch's. A job that failed with no test of its own, started only once every other failed job was done,
    // is their roll-up: theirs, the branch's where they all are, and never the pull request's by itself.
    const testsOn = (check: Check) => annotated.get(check) ?? []
    const byTests = failed.filter((check) => testsOn(check).length > 0 && testsOn(check).every((test) => compared.baseTests.has(test)))
    const others = (check: Check) => failed.filter((other) => other !== check)
    const rollUps = failed.filter((check) => {
      const started = check.startedAt
      return (
        testsOn(check).length === 0 &&
        others(check).length > 0 &&
        started != null &&
        others(check).every((other) => other.completedAt != null && other.completedAt <= started)
      )
    })
    const mainsAll = failed.every((check) => compared.onBaseToo.includes(check.name) || byTests.includes(check) || rollUps.includes(check))
    const onBaseToo = failing.filter(
      (name, index) =>
        compared.onBaseToo.includes(name) ||
        byTests.includes(failed[index] as Check) ||
        (mainsAll && rollUps.includes(failed[index] as Check)),
    )
    const passedOnBase = compared.passedOnBase.filter((name) => !onBaseToo.includes(name) && !rollUps.some((check) => check.name === name))
    const testsOnBase = [...new Set(byTests.flatMap(testsOn))]
    const main = [
      compared.main,
      ...(testsOnBase.length === 0
        ? []
        : [`${listed(testsOnBase)} fail${testsOnBase.length === 1 ? 's' : ''} on ${base}'s latest commit too.`]),
    ].join(' ')
    // Only a few logs are read, as on every other path that tells of failed checks: first those of jobs the default branch
    // passes, which name the pull request, then those it hasn't reported on, then those it fails too.
    const rank = (check: Check) => (passedOnBase.includes(check.name) ? 0 : onBaseToo.includes(check.name) ? 2 : 1)
    const toRead = failed.toSorted((a, b) => rank(a) - rank(b)).slice(0, LOGS_TO_LEAD)
    const reads = yield* Effect.forEach(
      toRead,
      (check) =>
        readLog(host, repository, check).pipe(
          Effect.map((read) => ({
            ...read,
            // Without its terminal colours, which only stand in the way of reading it, a person's or a lead's.
            log: read.log === null ? null : stripVTControlCharacters(read.log).trimEnd().split('\n').slice(-150).join('\n').slice(-12_000),
          })),
        ),
      { concurrency: LOGS_TO_LEAD },
    )
    // The tests they failed: each failed job's annotations as its runner left them, else the end of its log where it was read.
    const tests = [
      ...new Set(
        failed.flatMap((check) => {
          const named = testsOn(check)
          if (named.length > 0) return named
          const log = reads[toRead.indexOf(check)]?.log
          return log == null ? [] : testsInLog(log)
        }),
      ),
    ]
    const more = failed.length - reads.length
    return {
      queueSha,
      failing,
      ...(tests.length === 0 ? {} : { tests }),
      ...(testsOnBase.length === 0 ? {} : { testsOnBase }),
      logs: [
        ...reads.map((read) => (read.log !== null && read.url !== null ? `${logForLead(read)} Its page: ${read.url}` : logForLead(read))),
        ...(more === 0 ? [] : [unreadJobs(more)]),
      ],
      main,
      jobs: reads.map((read) => ({ name: read.name, url: read.url, tail: read.log, missing: read.missing })),
      pages: failed.map((check) => ({ name: check.name, url: check.url })),
      onBaseToo,
      passedOnBase,
    } satisfies QueueDetail
  })
