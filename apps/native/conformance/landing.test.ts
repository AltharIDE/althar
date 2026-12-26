import { deepEqual } from 'node:assert/strict'
import { test } from 'node:test'

import { waiting } from '../scripts/landing.ts'

test('what waits for the native app is its own, what opens its files, and what imports one that waits', () => {
  const changed = new Map([
    ['apps/native/Cargo.toml', ''],
    ['.github/workflows/native.yml', ''],
    ['apps/desktop/e2e/driver/packages.ts', "import release from '../../../native/release.ts'"],
    ['apps/desktop/e2e/theSwitch.spec.ts', "import { throughNative } from './driver/packages'"],
    ['apps/desktop/e2e/afterIt.spec.ts', "import { switched } from './theSwitch.spec.ts'"],
    ['apps/desktop/e2e/news.spec.ts', "import { launch } from './driver/driver'"],
    ['docs/plans/native/packages.md', "from './driver/packages'"],
  ])
  deepEqual(
    [...changed.keys()].filter((path) => !waiting(changed).has(path)),
    ['apps/desktop/e2e/news.spec.ts', 'docs/plans/native/packages.md'],
  )
})
