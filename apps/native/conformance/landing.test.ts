import { deepEqual } from 'node:assert/strict'
import { test } from 'node:test'

import { waiting } from '../scripts/landing.ts'

/** A module that imports `to`, in no words that pass for an import here. */
const importing = (to: string) => ['import it from', `'${to}'`].join(' ')

test('what waits for the native app is its own, what opens its files, and what imports one that waits', () => {
  const changed = new Map([
    ['apps/native/Cargo.toml', ''],
    ['.github/workflows/native.yml', ''],
    ['apps/desktop/e2e/driver/packages.ts', importing('../../../native/release.ts')],
    ['apps/desktop/e2e/theSwitch.spec.ts', importing('./driver/packages')],
    ['apps/desktop/e2e/afterIt.spec.ts', importing('./theSwitch.spec.ts')],
    ['apps/desktop/e2e/news.spec.ts', importing('./driver/driver')],
    ['docs/plans/native/packages.md', importing('./driver/packages')],
  ])
  deepEqual(
    [...changed.keys()].filter((path) => !waiting(changed).has(path)),
    ['apps/desktop/e2e/news.spec.ts', 'docs/plans/native/packages.md'],
  )
})
