import { defineConfig } from 'vite-plus'

/*
 * What is run by hand against this computer's own disk, never in CI: how fast
 * the store commits, at the runtime's settings and with a sync on every
 * commit, idle and with the disk busy (tests/real/commits.test.ts).
 */
export default defineConfig({
  test: {
    include: ['tests/real/*.test.ts'],
    environment: 'node',
    testTimeout: 60 * 60_000,
    hookTimeout: 60_000,
    // One file, one worker: its timings are its own.
    maxWorkers: 1,
    silent: false,
  },
})
