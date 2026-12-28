import { builtinModules } from 'node:module'
import { join } from 'node:path'

import { defineConfig } from 'vite-plus'

/* The fake agent as one file Node runs, for whichever runtime starts it. */
export default defineConfig({
  build: {
    ssr: true,
    outDir: 'dist',
    target: 'node22',
    rollupOptions: {
      input: { fakeAgent: join(import.meta.dirname, '../provider-adapters/src/testing/fakeAgentMain.ts') },
      external: [...builtinModules, ...builtinModules.map((name) => `node:${name}`)],
      output: { format: 'es', entryFileNames: '[name].js' },
    },
  },
  ssr: { noExternal: true, target: 'node' },
})
