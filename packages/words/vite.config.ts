import { defineConfig } from 'vite-plus'
import { testing } from '@althar/testing/vitest'

export default defineConfig({
  test: {
    ...testing('small'),
    include: ['tests/**/*.test.ts'],
    environment: 'node',
    coverage: {
      // The package's logic. The locale files (src/<locale>/) are its data, whose sentences are said, and so tested,
      // where they show: by the kit's tests and the app's.
      include: ['src/*.ts'],
      reporter: ['text', 'html'],
      // Checked when a test fails too, so a run that only quarantined tests fail still gates on it (@althar/testing).
      reportOnFailure: true,
      thresholds: { lines: 90, branches: 90 },
    },
  },
})
