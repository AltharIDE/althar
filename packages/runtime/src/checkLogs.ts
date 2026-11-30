import { type Check, type CodeHost, type ConnectorFailed, products, type Repository } from '@althar/connectors'
import { stripVTControlCharacters } from 'node:util'
import { Effect } from 'effect'

import { failingOnBase, passingOnBase, queueMainLine, type QueueDetail } from './pullRequestWords'
import { compareTests, type FailedTest, isRollUp, jobTests, type JobTests, TESTS_FROM_JOBS } from './queueTests'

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

/**
 * What the queue's build failed: its jobs on its merge-group commit, the ends
 * of a few of their logs (LOGS_TO_LEAD) and how many more failed, and the
 * repository's default branch at its latest commit on the same jobs (not the
 * pull request's target). A failed lookup retains its exact reason; it never
 * turns into an empty or successful check listing.
 */
export const queueDetailOf = (
  host: CodeHost,
  repository: Repository,
  queueSha: string | null | undefined,
  unread?: string | null,
  /** The host named the build without confirming it (`queueUnconfirmed`). */
  unconfirmed = false,
) =>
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
    // Each failed job's log end, read once whether for its tests or to give it.
    const logs = new Map<Check, LogRead>()
    const logOf = (check: Check) =>
      Effect.gen(function* () {
        const known = logs.get(check)
        if (known !== undefined) return known
        const read = yield* readLog(host, repository, check).pipe(
          Effect.map((read) => ({
            ...read,
            // Without its terminal colours, which only stand in the way of reading it, a person's or a lead's.
            log: read.log === null ? null : stripVTControlCharacters(read.log).trimEnd().split('\n').slice(-150).join('\n').slice(-12_000),
          })),
        )
        logs.set(check, read)
        return read
      })
    const testsOf = (checks: ReadonlyArray<Check>) =>
      Effect.forEach(
        checks.slice(0, TESTS_FROM_JOBS),
        (check) => jobTests(host, repository, check, (one) => Effect.map(logOf(one), (read) => read.log)),
        { concurrency: LOGS_TO_LEAD },
      ).pipe(Effect.map((tests) => new Map(checks.slice(0, TESTS_FROM_JOBS).map((check, index) => [check, tests[index] as JobTests]))))
    const evidence = yield* testsOf(failed)
    const compared = yield* host.branchHead(repository, base).pipe(
      Effect.flatMap((tip) =>
        host.checks(repository, tip, { strict: true }).pipe(
          Effect.flatMap((checks) => {
            const broken = checks.filter((check) => check.state === 'failed')
            return Effect.map(testsOf(broken), (onBase) => ({
              main: queueMainLine(`${base} (${tip.slice(0, 7)})`, failing, checks),
              onBaseToo: failingOnBase(failing, checks),
              passedOnBase: passingOnBase(failing, checks),
              baseTests: [...onBase.values()].flatMap((one) => one.tests),
              // Every check on it finished and every failure's tests read: a test not among them doesn't fail there.
              settled:
                checks.length > 0 &&
                checks.every((check) => check.state !== 'queued' && check.state !== 'running') &&
                broken.length <= TESTS_FROM_JOBS &&
                [...onBase.values()].every((one) => one.read),
            }))
          }),
        ),
      ),
      Effect.catch((error) =>
        Effect.succeed({
          main: `Couldn't compare with ${base}'s latest commit: ${lookupFailure(host, error)}.`,
          onBaseToo: [] as ReadonlyArray<string>,
          passedOnBase: [] as ReadonlyArray<string>,
          baseTests: [] as ReadonlyArray<FailedTest>,
          settled: false,
        }),
      ),
    )
    // Whose each failure is. By its tests where they were read, under whatever name the default branch's own CI gives the job:
    // every one failing the same way there too, the branch's; any that doesn't, the pull request's where the branch passes the
    // job, fails it otherwise, or has finished every check and failed none of them. Else by name, as the branch reports it.
    const testsOn = (check: Check) => evidence.get(check)?.tests ?? []
    // A test matched by name alone, from a log, is neither the branch's nor new: it decides nothing.
    const onMain = (test: FailedTest) => compared.baseTests.some((there) => compareTests(test, there) === 'same')
    const isNew = (test: FailedTest) => compared.baseTests.every((there) => compareTests(test, there) === 'different')
    const allOnMain = (check: Check) => testsOn(check).length > 0 && testsOn(check).every(onMain)
    const newTests = (check: Check) => testsOn(check).some(isNew)
    const steps = yield* Effect.forEach(
      failed.slice(0, TESTS_FROM_JOBS),
      (check) => (host.checkSteps?.(repository, check) ?? Effect.succeed(null)).pipe(Effect.orElseSucceed(() => null)),
      { concurrency: LOGS_TO_LEAD },
    )
    // A roll-up of the other failures follows them: the branch's where they all are, never the pull request's by itself.
    // Its workflow file is read only for a job its run already shows failing as a roll-up does.
    const rollUps: Array<Check> = []
    for (const [index, check] of failed.slice(0, TESTS_FROM_JOBS).entries()) {
      const others = failed.filter((other) => other !== check)
      const shaped = isRollUp(check, others, evidence.get(check), steps[index] ?? null, { text: '' }, { shapeOnly: true })
      if (!shaped) continue
      const workflow = yield* (host.checkWorkflow?.(repository, check) ?? Effect.succeed(null)).pipe(Effect.orElseSucceed(() => null))
      if (isRollUp(check, others, evidence.get(check), steps[index] ?? null, workflow)) rollUps.push(check)
    }
    const mains = failed.filter(
      (check) => allOnMain(check) || (compared.onBaseToo.includes(check.name) && !newTests(check) && !rollUps.includes(check)),
    )
    const theirs = rollUps.length > 0 && failed.every((check) => mains.includes(check) || rollUps.includes(check))
    const onBaseToo = failed.filter((check) => mains.includes(check) || (theirs && rollUps.includes(check))).map((check) => check.name)
    // On a build the host didn't confirm, nothing is the pull request's: the person hears so, and its lead isn't asked.
    const passedOnBase = failed
      .filter(
        (check) =>
          !unconfirmed &&
          !mains.includes(check) &&
          !rollUps.includes(check) &&
          (compared.passedOnBase.includes(check.name) ||
            (newTests(check) && (compared.onBaseToo.includes(check.name) || compared.settled))),
      )
      .map((check) => check.name)
    const testsOnBase = [
      ...new Set(
        failed.flatMap((check) =>
          testsOn(check)
            .filter(onMain)
            .map((test) => test.title),
        ),
      ),
    ]
    const main = [
      compared.main,
      ...(testsOnBase.length === 0
        ? []
        : [
            `${testsOnBase.length === 1 ? 'Its failing test fails' : `${testsOnBase.length} of its failing tests fail`} the same way on ${base}'s latest commit too.`,
          ]),
    ].join(' ')
    // Only a few logs are given, as on every other path that tells of failed checks: first those of jobs the default branch
    // passes, which name the pull request, then those it hasn't reported on, then those it fails too.
    const rank = (check: Check) => (passedOnBase.includes(check.name) ? 0 : onBaseToo.includes(check.name) ? 2 : 1)
    const toRead = failed.toSorted((a, b) => rank(a) - rank(b)).slice(0, LOGS_TO_LEAD)
    const reads = yield* Effect.forEach(toRead, logOf, { concurrency: LOGS_TO_LEAD })
    const tests = [...new Set(failed.flatMap((check) => testsOn(check).map((test) => test.title)))]
    const more = failed.length - reads.length
    return {
      queueSha,
      failing,
      ...(tests.length === 0 ? {} : { tests }),
      ...(testsOnBase.length === 0 ? {} : { testsOnBase }),
      ...(unconfirmed ? { unconfirmed: true } : {}),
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
