import { join } from 'node:path'

import { defineConfig } from 'vite-plus'

import { oneByte } from '../desktop/scripts/oneByte'

/*
 * What draws the app's mermaid diagrams in its web helper (scripts/diagrams/live.ts): one script, mermaid and all, read
 * in the first time a diagram shows. It goes beside the scripts the desktop builds for pages, where the app finds them.
 */
export default defineConfig({
  root: import.meta.dirname,
  plugins: [oneByte()],
  build: {
    outDir: join(import.meta.dirname, '../desktop/dist/overlay'),
    emptyOutDir: false,
    target: 'chrome140',
    // For the licences of what is in it (apps/native/scripts/package/notices.ts); no package carries it.
    sourcemap: 'hidden',
    minify: true,
    rollupOptions: {
      input: { diagram: 'scripts/diagrams/live.ts' },
      output: { format: 'iife', entryFileNames: '[name].js', charset: 'ascii', codeSplitting: false },
    },
  },
})
