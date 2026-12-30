import { deepEqual, equal } from 'node:assert/strict'
import { test } from 'node:test'

import { APP, RUST, waiting, withoutCrates, withoutPackage, withoutScripts } from '../scripts/landing.ts'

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
    [...changed.keys()].filter((path) => !waiting(changed, APP).has(path)),
    ['apps/desktop/e2e/news.spec.ts', 'docs/plans/native/packages.md'],
  )
})

/** A line of a module that opens a file of the runtime, in no words that pass for one here. */
const opening = (file: string) => `const at = '../../../../${['apps', 'runtime', file].join('/')}'`

test('what waits for the runtime is its own, what opens its files, and what imports one that waits, not what only names it', () => {
  const changed = new Map([
    ['apps/runtime/crates/kit/src/lib.rs', ''],
    ['packages/runtime-conformance/structure.js', ''],
    ['.github/workflows/runtime.yml', ''],
    ['packages/persistence-sqlite/vite.rust.config.ts', ''],
    ['packages/connectors/tests/held.ts', opening('vectors')],
    ['packages/connectors/tests/contract.ts', importing('./held')],
    ['lint/tables.js', importing('../packages/runtime-conformance/structure.js')],
    ['packages/runtime/src/policy/effort.ts', ` * (${opening('crates/rules')})`],
    ['vite.config.ts', opening('crates/*/vectors')],
    ['packages/contracts/rust/src/lib.rs', ''],
  ])
  deepEqual(
    [...changed.keys()].filter((path) => !waiting(changed, RUST).has(path)),
    ['packages/runtime/src/policy/effort.ts', 'vite.config.ts', 'packages/contracts/rust/src/lib.rs'],
  )
})

test('the lockfile, the Cargo workspace and the scripts are left without what waits', () => {
  const lock = [
    '  "workspaces": {',
    '    "packages/gone": {',
    '      "name": "@althar/gone",',
    '    },',
    '  },',
    '  "packages": {',
    '    "@althar/gone": ["@althar/gone@workspace:packages/gone"],',
    '',
    '  }',
  ].join('\n')
  equal(withoutPackage(lock, 'packages/gone', '@althar/gone'), '  "workspaces": {\n  },\n  "packages": {\n  }')
  equal(withoutCrates(`members = ["apps/worker", "${['apps', 'runtime', 'crates', '*'].join('/')}"]`), 'members = ["apps/worker"]')
  const manifest = { scripts: { check: 'vp check && bun scripts/a.ts --check', rust: 'vp test run --config b.ts', test: 'vp test run' } }
  deepEqual(JSON.parse(withoutScripts(JSON.stringify(manifest), ['scripts/a.ts', 'b.ts'])), {
    scripts: { check: 'vp check', test: 'vp test run' },
  })
})
