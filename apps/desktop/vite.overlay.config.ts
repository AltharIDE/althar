import { defineConfig } from 'vite-plus'

import { oneByte } from './scripts/oneByte'

/*
 * Point and comment's overlay (src/overlay): one script, which the main
 * process runs in a page's isolated world beside the conversation. A script
 * with no imports or exports of its own, wrapped in a function, so running
 * it again in a world that has it declares nothing twice.
 */
export default defineConfig({
  plugins: [oneByte()],
  build: {
    outDir: 'dist/overlay',
    emptyOutDir: false,
    target: 'chrome140',
    // For the licences of what is in it (apps/native/scripts/package/notices.ts); no package carries it.
    sourcemap: 'hidden',
    minify: false,
    rollupOptions: {
      input: { overlay: 'src/overlay/overlay.ts' },
      // In ASCII and without JSDoc, as main's is (vite.node.config.ts).
      output: { format: 'iife', entryFileNames: '[name].js', charset: 'ascii', comments: { legal: true, annotation: false, jsdoc: false } },
    },
  },
})
