import { defineConfig } from 'vite-plus'

import { testing } from './src/setup/vitest'

export default defineConfig({
  test: {
    include: ['tests/**/*.test.ts'],
    environment: 'node',
    ...testing('small'),
    coverage: {
      // Its own code, and what its tests read from outside any package: the lint rules (tests/lintRules.test.ts) and
      // the root's scripts (tests/structureMove.test.ts), but move.ts, the line that hands the command its arguments.
      include: ['src/**/*.ts', '../../lint/**/*.js', '../../scripts/**/*.ts'],
      exclude: ['src/index.ts', '../../scripts/structure/move.ts'],
      allowExternal: true,
      reporter: ['text', 'html'],
      // Checked when a test fails too, so a run that only quarantined tests fail still gates on it (src/quarantine).
      reportOnFailure: true,
      thresholds: { lines: 90, branches: 90 },
    },
  },
})
