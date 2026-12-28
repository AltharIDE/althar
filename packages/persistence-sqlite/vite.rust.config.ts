import { defineConfig } from 'vite-plus'
import { testing } from '@althar/testing/vitest'

/*
 * The store both ways: what Rust's store (althar-record, apps/runtime/crates/record) makes, this one opens, and the
 * reverse, and neither opens what the other holds (tests/database/rustMade.test.ts). They build and run the crate's
 * example, so they run in the runtime's CI job (runtime.yml), where Rust is, rather than with this package's own tests.
 */
export default defineConfig({
  test: {
    ...testing('large'),
    include: ['tests/database/rustMade.test.ts'],
    environment: 'node',
    // Building the example, SQLite and all, the first time.
    hookTimeout: 15 * 60_000,
    maxWorkers: 1,
  },
})
