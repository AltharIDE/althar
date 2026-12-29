import { defineConfig } from 'vite-plus'

/** The standalone workspace of separateWorkspace.ts, bundled by the production host's rules, as networkHost.config.ts bundles its own. */
export default defineConfig({
  // The ids apps/host/vite.config.ts bakes in, none here: the test workspace offers no browser sign-in.
  define: { __ALTHAR_SIGN_IN__: JSON.stringify({ github: '', githubApp: '', gitlab: '', linear: '', copilot: '' }) },
  build: {
    ssr: 'e2e/separateWorkspace.ts',
    outDir: 'test-results/separate-workspace',
    target: 'node24',
    rollupOptions: { external: ['sharp', 'node-pty'], output: { entryFileNames: 'separate-workspace.js' } },
  },
  ssr: { noExternal: true, target: 'node' },
})
