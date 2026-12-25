import { defineConfig } from 'vite-plus'
import { testing } from '@althar/testing/vitest'

/*
 * The workspace's link and relayed door with the real relay, `althar-relay`
 * (apps/relay), run as its own process: tests/relay/*.test.ts. They need the
 * relay built first (`cargo build -p althar-relay`), so they run in the
 * relay's CI job (relay.yml) rather than with the runtime's own tests.
 */
export default defineConfig({
  test: {
    ...testing('large'),
    include: ['tests/relay/*.test.ts'],
    environment: 'node',
    // Each test starts a node of its own; one at a time keeps their ports and logs apart.
    maxWorkers: 1,
    silent: 'passed-only',
  },
})
