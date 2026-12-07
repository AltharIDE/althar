/*
 * Files what a CI job's tests found (the lines the reporters wrote to FLAKY_REPORT) on GitHub issues labelled `flaky`,
 * one per test. A flaky test, which failed and then passed on its retry, gets a new issue if it wasn't seen before, or
 * a comment on its issue, reopening it if it was closed. A quarantined test that failed every time (quarantine.ts) gets
 * a comment on its open issue, reopening it if it was closed while the job ran. Each comment says where it happened:
 * the platform, the job, and the pull request, merge queue or main it ran for. A new issue says when its quarantine
 * ends (quarantine.ts); tend.ts names its owner on it that night.
 *
 * First it writes the job's summary of its quarantine: the lapsed tests it skipped, the quarantined tests that failed,
 * and a warning when too many are quarantined or they couldn't be read. Run by .github/actions/flaky after a job's tests, whether they passed or
 * not; it never fails the job.
 */
import { execFileSync } from 'node:child_process'
import { appendFileSync, existsSync, readFileSync } from 'node:fs'

import { afterFix } from './afterFix'
import { type Flaky, LABEL, titleOf } from './flaky'
import { day, held, lapsesAt, summary } from './quarantine'

/** The pull request, merge queue entry or branch this run is for. */
const where = (env: NodeJS.ProcessEnv) => {
  const ref = env.GITHUB_REF ?? ''
  const pull = /^refs\/pull\/(\d+)\//.exec(ref)
  if (pull) return `pull request #${pull[1]}`
  const queued = /gh-readonly-queue\/[^/]+\/pr-(\d+)-/.exec(ref)
  if (queued) return `the merge queue, for #${queued[1]}`
  return env.GITHUB_REF_NAME ?? ref
}

/** What the job's reporters wrote, one entry a test: a job that runs a test more than once reports it once. */
const found = (path: string | undefined) => {
  try {
    const lines = path !== undefined && existsSync(path) ? readFileSync(path, 'utf8').split('\n') : []
    return new Map(
      lines
        .filter((line) => line.trim() !== '')
        .map((line) => JSON.parse(line) as Flaky)
        .map((test) => [titleOf(test), test]),
    )
  } catch (error) {
    process.stdout.write(`::warning title=Flaky tests::Couldn't read what the tests reported: ${String(error).split('\n')[0]}\n`)
    return new Map<string, Flaky>()
  }
}

/**
 * Writes the job's summary, and files what its tests found, as the file's comment says, from the job's environment.
 * `gh` runs gh and gives what it printed.
 */
export const report = (
  env = process.env,
  gh = (...args: ReadonlyArray<string>) => execFileSync('gh', args, { encoding: 'utf8' }).trim(),
) => {
  const tests = found(env.FLAKY_REPORT)
  const repository = `${env.GITHUB_SERVER_URL}/${env.GITHUB_REPOSITORY}`

  try {
    const said = summary(
      // Not undefined, which would read this process's QUARANTINE whatever `env` says.
      held(env.QUARANTINE ?? ''),
      [...tests.values()].filter((test) => test.quarantined !== undefined),
      repository,
    )
    if (said !== '' && env.GITHUB_STEP_SUMMARY) appendFileSync(env.GITHUB_STEP_SUMMARY, said)
  } catch (error) {
    process.stdout.write(`::warning title=Quarantined tests::Couldn't write the job's summary: ${String(error).split('\n')[0]}\n`)
  }

  if (tests.size === 0) return
  try {
    const run = `${repository}/actions/runs/${env.GITHUB_RUN_ID}`
    const context = `${env.RUNNER_OS ?? 'CI'}, job ${env.GITHUB_JOB ?? '?'}, ${where(env)}.\n\n${run}`
    gh('label', 'create', LABEL, '--color', 'D93F0B', '--description', 'A test that failed, then passed when CI ran it again', '--force')
    const known = JSON.parse(
      gh('issue', 'list', '--label', LABEL, '--state', 'all', '--limit', '1000', '--json', 'number,title,state'),
    ) as ReadonlyArray<{
      number: number
      title: string
      state: 'OPEN' | 'CLOSED'
    }>
    for (const [title, test] of tests) {
      const quarantined = test.quarantined !== undefined
      const said = quarantined
        ? `Failed, on its retry too, and didn't fail the job: it's quarantined while this is open. ${context}`
        : `Failed, then passed on its retry: ${context}`
      const failed =
        test.error === undefined ? '' : `\n\n${quarantined ? 'It' : 'The first run'} failed with:\n\n\`\`\`\n${test.error}\n\`\`\``
      const issue = known.find((one) => one.title === title)
      if (issue?.state === 'OPEN') gh('issue', 'comment', String(issue.number), '--body', `${said}${failed}`)
      else if (issue) {
        let containsFix = true
        try {
          containsFix = afterFix(gh, env.GITHUB_REPOSITORY ?? '', issue.number, env.GITHUB_SHA)
        } catch (error) {
          process.stdout.write(
            `::warning title=Flaky tests::Couldn't check whether #${issue.number}'s fix was tested: ${String(error).split('\n')[0]}\n`,
          )
        }
        if (containsFix)
          gh('issue', 'reopen', String(issue.number), '--comment', `${quarantined ? 'Failed again' : 'Flaky again'}.\n\n${said}${failed}`)
        else
          gh(
            'issue',
            'comment',
            String(issue.number),
            '--body',
            `This run did not contain the change that closed this issue; leaving it closed.\n\n${said}${failed}`,
          )
      } else
        gh(
          'issue',
          'create',
          '--title',
          title,
          '--label',
          LABEL,
          '--body',
          `\`${test.file}\` › ${test.name} failed in CI, then passed when it ran again. The retry let the change through, but until the cause is found and fixed, this test says nothing reliable. Each comment is another time it happened; CI reopens this if it happens after it's closed.\n\nWhile this is open, the test is quarantined: it still runs in CI, but when it fails, on its retry too, it doesn't fail the job, and the failure is said here. Close this from the pull request that fixes it, and it fails CI again.\n\nThe quarantine lasts until ${day(lapsesAt({ opened: new Date().toISOString() }))}, a week, or until the test fails on its retry twice in a day, when it is broken, not flaky. Then it lapses: the test is skipped in CI but at night, where it gates, and this is labelled \`broken\`. Its owner, who last changed what it covers, is named here tonight.\n\n${said}${failed}`,
        )
    }
  } catch (error) {
    // A pull request from a fork can't file issues; the warnings on its run still say what was flaky or quarantined.
    process.stdout.write(`::warning title=Flaky tests::Couldn't file the flaky tests as issues: ${String(error).split('\n')[0]}\n`)
  }
}

if ((process.argv[1] ?? '').replaceAll('\\', '/').endsWith('/report.ts')) report()
