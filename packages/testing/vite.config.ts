import { defineConfig } from 'vite-plus'

import { testing } from './src/setup/vitest'

export default defineConfig({
  test: {
    include: ['tests/**/*.test.ts'],
    environment: 'node',
    ...testing('small'),
    coverage: {
      include: ['src/**/*.ts'],
      exclude: ['src/index.ts'],
      reporter: ['text', 'html'],
      // Checked when a test fails too, so a run that only quarantined tests fail still gates on it (src/quarantine).
      reportOnFailure: true,
      thresholds: { lines: 90, branches: 90 },
    },
  },
})
