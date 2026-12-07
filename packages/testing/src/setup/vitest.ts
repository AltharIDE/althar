// With its extension: Node loads this file itself, for a package's Vitest config, and needs it.
import { budget, type Size } from '../budget/budget.ts'

/**
 * What each package's Vitest config spreads into `test`, for the size of its tests (budget/budget.ts). Each test, and each
 * hook, may take its size's budget here, and its waits give up a little before that (budget/deadline.ts, set up before each
 * test). A package with setup files of its own puts them after `setupFiles` here.
 *
 * In CI a test that fails runs once more, so one that fails only now and then doesn't stop a merge. One that passes
 * only then is flaky, and is reported as such (reporters/reporter.ts): it stays in sight until its cause is fixed, and while its
 * issue is open its failures don't fail CI (quarantine/quarantine.ts). Locally nothing runs twice and nothing is quarantined, so
 * a flaky test fails where it is written. `ci` is whether this runs in CI, which GitHub Actions says with CI.
 */
export const testing = (size: Size, ci = process.env.CI === 'true') => ({
  testTimeout: budget[size],
  hookTimeout: budget[size],
  setupFiles: ['@althar/testing/setup'],
  retry: ci ? 1 : 0,
  reporters: ci ? ['default', 'github-actions', '@althar/testing/reporter'] : ['default'],
})
