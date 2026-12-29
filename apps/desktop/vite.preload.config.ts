import { defineConfig } from 'vite-plus'

import { oneByte } from './scripts/oneByte'

/* The window's preload script. A sandboxed preload must be CommonJS. */
export default defineConfig({
  plugins: [oneByte()],
  build: {
    ssr: true,
    outDir: 'dist/preload',
    emptyOutDir: false,
    target: 'node24',
    // For the licences of what is in it (scripts/notices.ts); no package carries it.
    sourcemap: 'hidden',
    rollupOptions: {
      input: { preload: 'src/preload/preload.ts' },
      external: ['electron'],
      // In ASCII and without JSDoc, as main's is (vite.node.config.ts).
      output: { format: 'cjs', entryFileNames: '[name].cjs', charset: 'ascii', comments: { legal: true, annotation: false, jsdoc: false } },
    },
  },
})
