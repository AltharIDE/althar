import { join } from 'node:path'

/*
 * The Rust runtime's answers held to the TypeScript's (compare.ts), run from packages/runtime, whose dependencies it
 * uses:
 *
 *   cd packages/runtime && bunx vp test run --config ../../apps/runtime/compare/vite.config.ts
 *
 * It builds `althar-runtime` with cargo, unless ALTHAR_RUNTIME names it built already.
 */
// With slashes on Windows too, as Vite names files and reads a glob.
const here = import.meta.dirname.replaceAll('\\', '/')
const packages = join(here, '../../../packages/runtime').replaceAll('\\', '/')

export default {
  root: packages,
  plugins: [
    {
      // These files are in no package, so what they import by name is found as the runtime's own tests find it.
      name: 'althar-as-the-runtime',
      enforce: 'pre' as const,
      async resolveId(
        this: { resolve: (id: string, from: string, options: { skipSelf: boolean }) => Promise<unknown> },
        id: string,
        from: string | undefined,
      ) {
        if (from === undefined || !from.startsWith(here) || /^[./]|^node:/.test(id)) return null
        return this.resolve(id, join(packages, 'tests/support/support.ts'), { skipSelf: true })
      },
    },
  ],
  server: { fs: { strict: false } },
  test: {
    dir: here,
    include: [`${here}/*.test.ts`],
    environment: 'node',
    testTimeout: 5 * 60_000,
    // Building the runtime, SQLite and all, the first time, and making the stores.
    hookTimeout: 15 * 60_000,
    maxWorkers: 1,
    setupFiles: ['@althar/testing/setup'],
    silent: 'passed-only' as const,
  },
}
