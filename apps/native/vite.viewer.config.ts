import { join } from 'node:path'

import { documents } from '@althar/documents/vite'
import { defineConfig } from 'vite-plus'

import { oneByte } from '../desktop/scripts/oneByte'

/*
 * The page that shows a file in the app's web helper (scripts/viewer/shown.ts): the desktop's viewer, with what reads each
 * kind of file apart, so each loads as the first of its kind opens. It goes beside the bundles the desktop builds, where
 * the app finds them.
 */
export default defineConfig({
  root: join(import.meta.dirname, 'scripts/viewer'),
  base: './',
  plugins: [documents(), oneByte()],
  css: { modules: { localsConvention: 'camelCaseOnly' } },
  build: {
    outDir: join(import.meta.dirname, '../desktop/dist/viewer'),
    emptyOutDir: true,
    target: 'chrome140',
    // For the licences of what is in it (apps/native/scripts/package/notices.ts); no package carries it.
    sourcemap: 'hidden',
    chunkSizeWarningLimit: 2_000,
    rollupOptions: {
      output: { charset: 'ascii' },
      // The icons' "use client", which says nothing here.
      onwarn: (warning, warn) => {
        if (warning.code !== 'MODULE_LEVEL_DIRECTIVE') warn(warning)
      },
    },
  },
})
