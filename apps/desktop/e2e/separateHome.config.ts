import { defineConfig } from 'vite-plus'

/** The standalone home of separateHome.ts, bundled by the production host's rules, as networkHost.config.ts bundles its own. */
export default defineConfig({
  // The ids apps/host/vite.config.ts bakes in, none here: the test home offers no browser sign-in.
  define: { __ALTHAR_SIGN_IN__: JSON.stringify({ github: '', githubApp: '', gitlab: '', linear: '', copilot: '' }) },
  build: {
    ssr: 'e2e/separateHome.ts',
    outDir: 'test-results/separate-home',
    target: 'node24',
    rollupOptions: { external: ['sharp', 'node-pty'], output: { entryFileNames: 'separate-home.js' } },
  },
  ssr: { noExternal: true, target: 'node' },
})
