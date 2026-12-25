import { join } from 'node:path'

import { documents } from '@althar/documents/vite'
import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite-plus'
import { testing } from '@althar/testing/vitest'
import DurationSequencer from '@althar/testing/sequencer'

import { oneByte } from './scripts/oneByte'

const pages = join(import.meta.dirname, 'src/renderer')

/* The window: a React app, loaded from a file, so its paths are relative. */
export default defineConfig(({ mode }) => ({
  root: 'src/renderer',
  base: './',
  plugins: [react(), documents(), oneByte()],
  css: {
    modules: {
      localsConvention: 'camelCaseOnly',
      generateScopedName: mode === 'production' ? '[local]_[hash:base64:5]' : '[name]__[local]__[hash:base64:4]',
    },
  },
  // One bundle is right for a page read from disk; there is no network to split it for. What shows a PDF, an Office file
  // or a notebook is apart all the same: each loads as the first of its kind opens, so the window starts as it did. The edge of the screen (the
  // island round the notch, or the menu bar's sheet) is a page built apart, after this one (vite.edge.config.ts).
  build: {
    outDir: '../../dist/renderer',
    emptyOutDir: true,
    target: 'chrome140',
    sourcemap: true,
    chunkSizeWarningLimit: 2_000,
    rollupOptions: {
      input: { index: join(pages, 'index.html') },
      // In ASCII, so V8 keeps the script a byte a character: one character past Latin-1 makes it two (vite.node.config.ts).
      output: { charset: 'ascii' },
    },
  },
  test: {
    ...testing('medium'),
    // CI splits the tests between machines by how long each file takes (packages/testing/src/ci/select.ts).
    sequence: { sequencer: DurationSequencer },
    root: '.',
    include: ['tests/**/*.test.{ts,tsx}'],
    environment: 'jsdom',
    // The shared setup (@althar/testing), then this package's own.
    setupFiles: ['@althar/testing/setup', 'tests/setup.ts'],
    coverage: {
      include: ['src/renderer/**/*.{ts,tsx}'],
      // The entry and the routes wire the app together; what they use is tested on its own, and the whole in the end-to-end tests.
      exclude: [
        'src/renderer/main.tsx',
        'src/renderer/edge.tsx',
        'src/renderer/data/open.ts',
        'src/renderer/router.tsx',
        'src/renderer/root.ts',
        'src/renderer/features/*/route.tsx',
      ],
      reporter: ['text', 'html', 'json'],
      // Checked when a test fails too, so a run that only quarantined tests fail still gates on it (@althar/testing).
      reportOnFailure: true,
      thresholds: { lines: 90, branches: 90 },
    },
  },
}))
