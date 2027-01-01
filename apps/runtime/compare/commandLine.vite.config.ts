import { join } from 'node:path'

/*
 * apps/cli as it is built, but for its agents where ALTHAR_FAKE_AGENTS is set: the app's fake ones (apps/desktop's
 * fakeAgents.ts), as the Rust one's `testing` feature has them.
 */
const fakes = join(import.meta.dirname, '../../desktop/src/runtime/fakeAgents.ts')
const main = join(import.meta.dirname, '../../cli/src/main.ts')
const LAST = '  release: true,\n'

export default {
  plugins: [
    {
      name: 'althar-fake-agents',
      enforce: 'pre' as const,
      transform(code: string, id: string) {
        if (id.split('?')[0]?.replaceAll('\\', '/') !== main.replaceAll('\\', '/')) return null
        if (!code.includes(LAST)) throw new Error('apps/cli starts its runtime otherwise: this has to say its agents anew')
        const agents = "  ...(process.env.ALTHAR_FAKE_AGENTS === '1' ? { agents: fakeAgents } : {}),\n"
        return `import { fakeAgents } from ${JSON.stringify(fakes)}\n${code.replace(LAST, LAST + agents)}`
      },
    },
  ],
  build: {
    ssr: 'src/main.ts',
    outDir: 'dist/faked',
    target: 'node22',
    rollupOptions: { external: ['sharp'], output: { entryFileNames: 'althar.js' } },
  },
  ssr: { noExternal: true as const, target: 'node' as const },
}
