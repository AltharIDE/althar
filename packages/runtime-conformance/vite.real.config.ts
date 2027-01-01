import { defineConfig } from 'vite-plus'

/*
 * Both runtimes with the real agents on this computer, none of them signed in: `bun run test:agents`, by hand, and never
 * in CI, as what is found here is this computer's.
 */
export default defineConfig({
  test: {
    include: ['tests/real/*.test.ts'],
    environment: 'node',
    globalSetup: ['tests/programs.ts'],
    testTimeout: 300_000,
    hookTimeout: 60_000,
    fileParallelism: false,
  },
})
