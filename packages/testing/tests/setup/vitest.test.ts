import { afterEach, expect, test, vi } from 'vite-plus/test'

import { budget } from '../../src/budget/budget'
import { refusedList, takeRefused } from '../../src/setup/refused'
import { testing } from '../../src/setup/vitest'

afterEach(() => vi.unstubAllEnvs())

test('gives a package’s tests and hooks their size’s time, under the shared setup, with nothing run twice on a computer', () => {
  expect(testing('medium', false)).toEqual({
    testTimeout: budget.medium,
    hookTimeout: budget.medium,
    setupFiles: ['@althar/testing/setup'],
    retry: 0,
    reporters: ['default'],
  })
})

test('retries a failed test once in CI, and reports the tests that needed it', () => {
  const ci = { retry: 1, reporters: ['default', 'github-actions', '@althar/testing/reporter'] }
  expect(testing('small', true)).toMatchObject({ testTimeout: budget.small, ...ci })
  // As GitHub Actions says it runs.
  vi.stubEnv('CI', 'true')
  expect(testing('large')).toMatchObject({ testTimeout: budget.large, hookTimeout: budget.large, ...ci })
  vi.stubEnv('CI', undefined)
  expect(testing('large')).toMatchObject({ retry: 0, reporters: ['default'] })
})

test('lets a test take a refused move it meant, so the setup doesn’t fail it', () => {
  refusedList().push('task 1: done → running')
  expect(takeRefused()).toEqual(['task 1: done → running'])
  expect(takeRefused()).toEqual([])
})
