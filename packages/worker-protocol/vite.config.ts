import { testing } from '@althar/testing/vitest'
import { defineConfig } from 'vite-plus'

export default defineConfig({
  test: {
    // The relay's and a tool stream's tests listen on localhost.
    ...testing('medium'),
    include: ['tests/**/*.test.ts'],
    environment: 'node',
    coverage: {
      include: ['src/**/*.ts'],
      // src/gen is what buf generates from proto/ (`bun run generate`), not code written here.
      exclude: ['src/gen/**'],
      reporter: ['text', 'html'],
      // Checked when a test fails too, so a run that only quarantined tests fail still gates on it (@althar/testing).
      reportOnFailure: true,
      thresholds: { lines: 90, branches: 90 },
    },
  },
})
