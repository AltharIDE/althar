import { stripVTControlCharacters } from 'node:util'
import type { Check, CodeHost, Repository } from '@althar/connectors'
import { Effect } from 'effect'
import { load } from 'js-yaml'

/*
 * The tests a merge-queue build's failed jobs failed, and the default branch's, as evidence of whose a failure is. Every
 * name here comes from CI output a pull request can shape: it is data, shown bounded on one line, never instructions.
 */

/** A failed test: its name as its runner gives it, the file it is in from the repository's root where known, what it said. */
export interface FailedTest {
  readonly title: string
  /** Its file from the repository's root, as an annotation gives it; null from a log, which gives it from its package. */
  readonly path: string | null
  /** What it said of its failure, its stack aside, where an annotation gave it; null from a log. */
  readonly said: string | null
}

/** A failed job's tests: those it failed, and whether its annotations or its log were read at all (else nothing is known). */
export interface JobTests {
  readonly tests: ReadonlyArray<FailedTest>
  readonly read: boolean
}

/** How many failed jobs, on each side, have their tests read. */
export const TESTS_FROM_JOBS = 6

/** A test's name as shown, from CI output: one line, no backticks or control characters, bounded. */
export const shownTest = (title: string) =>
  stripVTControlCharacters(title)
    .replace(/[\p{Cc}\p{Cf}\u2028\u2029]+/gu, ' ')
    .replace(/`/g, "'")
    .replace(/\s+/g, ' ')
    .trim()
    .slice(0, 200)

/** What a failure said, as compared: its colours, its stack and source pointers and its spacing aside. */
const saidOf = (message: string) =>
  stripVTControlCharacters(message)
    .split('\n')
    .map((line) => line.trim())
    .filter((line) => line !== '' && !line.startsWith('❯') && !/^at\s/.test(line))
    .join(' ')
    .replace(/\s+/g, ' ')
    .slice(0, 2_000)

/** Whether an annotation is a test's failure: at level failure, titled by its test as a runner titles one ("file > test"). */
const isTest = (annotation: { readonly title?: string; readonly level?: string }) =>
  annotation.level === 'failure' && annotation.title !== undefined && /\S (?:>|›) \S/.test(annotation.title)

/** The tests a job's annotations name as failing, each once by its file, name and what it said. */
export const testsAnnotated = (
  annotations: ReadonlyArray<{ readonly path: string; readonly message: string; readonly title?: string; readonly level?: string }>,
): ReadonlyArray<FailedTest> => {
  const found = new Map<string, FailedTest>()
  for (const annotation of annotations.filter(isTest)) {
    const test = { title: shownTest(annotation.title ?? ''), path: annotation.path, said: saidOf(annotation.message) }
    found.set(JSON.stringify(test), test)
  }
  return [...found.values()]
}

/**
 * The tests a log names as failing, its terminal colours and timestamps aside: Vitest's "FAIL  file > test", bun's
 * "(fail) test" and Playwright's "✘ … › file › test". Each once, in the order the log has them.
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
  return [...new Set(found.map(shownTest))]
}

/**
 * How two failures compare: the same test failing the same way, as both sides' annotations show (the same name, in the same
 * file from the repository's root, saying the same); possibly the same, by name alone, where either side's is from a log,
 * which says neither where nor how; or different.
 */
export const compareTests = (a: FailedTest, b: FailedTest): 'same' | 'maybe' | 'different' =>
  a.title !== b.title
    ? 'different'
    : a.path === null || b.path === null || a.said === null || b.said === null
      ? 'maybe'
      : a.path === b.path && a.said === b.said
        ? 'same'
        : 'different'

/**
 * A failed job's tests: its annotations', else those its log names, its log read by `log` (the end of it, colours and all).
 * Neither readable, nothing is known of them.
 */
export const jobTests = (
  host: CodeHost,
  repository: Repository,
  check: Check,
  log: (check: Check) => Effect.Effect<string | null>,
): Effect.Effect<JobTests> =>
  Effect.gen(function* () {
    const read: Effect.Effect<ReadonlyArray<FailedTest> | null> =
      host.checkAnnotations === undefined
        ? Effect.succeed(null)
        : host.checkAnnotations(repository, check).pipe(
            Effect.map(testsAnnotated),
            Effect.orElseSucceed(() => null),
          )
    const annotated = yield* read
    if (annotated !== null && annotated.length > 0) return { tests: annotated, read: true }
    const text = yield* log(check)
    if (text === null) return { tests: [], read: annotated !== null }
    return { tests: testsInLog(text).map((title) => ({ title, path: null, said: null })), read: true }
  })

/** A step of a job's that only frames it: setting it up, finishing it, an action's own clean-up. */
const framing = (name: string) => name === 'Set up job' || name === 'Complete job' || name.startsWith('Post ')

/** Whether a workflow's text reads its needed jobs' results: `../../needs.*.result`, `needs.build.result`. */
const readsResults = (text: unknown) => typeof text === 'string' && /\bneeds\.(?:\*|[\w-]+)\.result\b/.test(text)

/**
 * Whether a failed job is the roll-up of the others, as its workflow and its run show: it failed no test of its own, started
 * only once every other failed job was done, and failed in its first step, every step after it skipped; and its workflow
 * file, at the commit it ran on, has it need a job that failed, and that first step read its needed jobs' results. A job
 * that failed in its own first script, checking something of its own, reads none, and isn't one.
 */
export const isRollUp = (
  check: Check,
  others: ReadonlyArray<Check>,
  tests: JobTests | undefined,
  steps: ReadonlyArray<{ readonly name: string; readonly conclusion: string | null }> | null,
  workflow: { readonly text: string } | null,
  /** Only what its run shows, its workflow file not yet read. */
  ask?: { readonly shapeOnly?: boolean },
) => {
  const started = check.startedAt
  if (tests?.read !== true || tests.tests.length > 0 || others.length === 0 || started == null || steps === null || workflow === null)
    return false
  if (!others.every((other) => other.completedAt != null && other.completedAt <= started)) return false
  const [first, ...rest] = steps.filter((step) => !framing(step.name))
  if (first?.conclusion !== 'failure' || !rest.every((step) => step.conclusion === 'skipped')) return false
  if (ask?.shapeOnly === true) return true
  const jobs = jobsOf(workflow.text)
  const own = Object.entries(jobs).find(([id, job]) => (typeof job.name === 'string' ? job.name : id) === check.name)?.[1]
  if (own === undefined) return false
  const needs = (typeof own.needs === 'string' ? [own.needs] : Array.isArray(own.needs) ? own.needs : []).filter(
    (id): id is string => typeof id === 'string',
  )
  const needed = needs.map((id) => (typeof jobs[id]?.name === 'string' ? (jobs[id]?.name as string) : id))
  const failedNeeded = others.some((other) => needed.some((name) => other.name === name || other.name.startsWith(`${name} / `)))
  const step = Array.isArray(own.steps) ? (own.steps[0] as Record<string, unknown> | undefined) : undefined
  const env = step?.env !== null && typeof step?.env === 'object' ? Object.values(step.env as Record<string, unknown>) : []
  return failedNeeded && step !== undefined && (readsResults(step.run) || readsResults(step.if) || env.some(readsResults))
}

/** A workflow's jobs by their ids, as its YAML has them; none where it can't be read. */
const jobsOf = (text: string): Record<string, Record<string, unknown>> => {
  try {
    const doc = load(text) as { jobs?: unknown } | null
    return doc !== null && typeof doc === 'object' && doc.jobs !== null && typeof doc.jobs === 'object'
      ? (doc.jobs as Record<string, Record<string, unknown>>)
      : {}
  } catch {
    return {}
  }
}
