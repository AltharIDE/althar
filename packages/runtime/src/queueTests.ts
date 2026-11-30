import { stripVTControlCharacters } from 'node:util'
import type { Check, CodeHost, Repository } from '@althar/connectors'
import { Effect } from 'effect'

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
 * Whether two failures are the same test failing the same way: the same name, in the same file and saying the same, where
 * both sides know those. A log knows neither, so a name alone matches it.
 */
export const sameTest = (a: FailedTest, b: FailedTest) =>
  a.title === b.title &&
  (a.path === null || b.path === null || a.path === b.path) &&
  (a.said === null || b.said === null || a.said === b.said)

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

/** A step that uses an action ("Run actions/checkout@v5", "Run ./.github/actions/x") rather than a script of the job's own. */
const usesAction = (name: string) => /^Run (?:\.\/|[\w.-]+\/[\w.-]+(?:\/\S*)?@)/.test(name)

/**
 * Whether a failed job is the roll-up of the others: it failed no test, started only once every other failed job was done,
 * and failed in its first step, a script of its own before it checked anything out or did anything else, every step after it
 * skipped. That is a job that read its dependencies' results and failed for them; a later job that failed in its own work
 * (checkout, setup, its own tests) isn't.
 */
export const isRollUp = (
  check: Check,
  others: ReadonlyArray<Check>,
  tests: JobTests | undefined,
  steps: ReadonlyArray<{ readonly name: string; readonly conclusion: string | null }> | null,
) => {
  const started = check.startedAt
  if (tests?.read !== true || tests.tests.length > 0 || others.length === 0 || started == null || steps === null) return false
  if (!others.every((other) => other.completedAt != null && other.completedAt <= started)) return false
  const [first, ...rest] = steps.filter((step) => !framing(step.name))
  return (
    first !== undefined &&
    first.conclusion === 'failure' &&
    first.name.startsWith('Run ') &&
    !usesAction(first.name) &&
    rest.every((step) => step.conclusion === 'skipped')
  )
}
