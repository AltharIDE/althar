import { testing } from '@althar/testing/vitest'
import { defineConfig } from 'vite-plus'

export default defineConfig({
  test: {
    ...testing('large'),
    include: ['tests/**/*.test.ts'],
    // By hand, with the real agents (vite.real.config.ts).
    exclude: ['tests/real/**'],
    environment: 'node',
    // Built once for the run, from the sources as they are: the TypeScript runtime and the fake agent.
    globalSetup: ['tests/programs.ts'],
    // Each file has a runtime or two up at a time, some 250 MB each.
    maxWorkers: 2,
    coverage: {
      include: ['src/**/*.ts'],
      exclude: ['src/index.ts'],
      reporter: ['text', 'html'],
      reportOnFailure: true,
      thresholds: { lines: 90, branches: 90 },
    },
  },
})
