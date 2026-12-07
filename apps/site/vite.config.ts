import { readdir, readFile } from 'node:fs/promises'
import { basename, resolve } from 'node:path'

import react from '@vitejs/plugin-react'
import { defineConfig, type Plugin } from 'vite-plus'
import { testing } from '@althar/testing/vitest'

/*
 * Each page is rendered to its own HTML after the build, by
 * scripts/prerender.ts, from the renderer `vp build --ssr` makes.
 */

/**
 * The wallpapers are the brand pack's (brand/export/wallpaper), kept once:
 * served from there at /wallpaper/ in development, and copied into the build.
 */
const WALLPAPERS = resolve(import.meta.dirname, '../../brand/export/wallpaper')
const wallpapers = (): Plugin => ({
  name: 'wallpapers',
  configureServer(server) {
    server.middlewares.use('/wallpaper', (req, res, next) => {
      const name = basename(decodeURIComponent((req.url ?? '').split('?')[0] ?? ''))
      readFile(resolve(WALLPAPERS, name)).then(
        (body) => {
          res.setHeader('content-type', 'image/jpeg')
          res.end(body)
        },
        () => next(),
      )
    })
  },
  async generateBundle() {
    if (this.environment.config.consumer === 'server') return
    for (const name of await readdir(WALLPAPERS))
      if (name.endsWith('.jpg'))
        this.emitFile({ type: 'asset', fileName: `wallpaper/${name}`, source: await readFile(resolve(WALLPAPERS, name)) })
  },
})

/** The review seal, served in development as the site's Worker serves it (worker/index.ts), which the build leaves to wrangler. */
const seals = (): Plugin => ({
  name: 'seals',
  configureServer(server) {
    server.middlewares.use('/seal', (req, res, next) => {
      server.ssrLoadModule('/worker/index.ts').then(async (worker) => {
        const { seal } = worker as typeof import('./worker/index')
        const answer = seal(new Request(`http://localhost/seal${req.url ?? ''}`, { method: req.method ?? 'GET' }))
        res.statusCode = answer.status
        answer.headers.forEach((value, key) => res.setHeader(key, value))
        res.end(Buffer.from(await answer.arrayBuffer()))
      }, next)
    })
  },
})

/** The day of the build, in UTC: the client and the renderer are built minutes apart, so both read the same. */
const BUILT_ON = new Date().toISOString().slice(0, 10)

export default defineConfig(({ mode }) => ({
  plugins: [react(), wallpapers(), seals()],
  define: { 'import.meta.env.BUILT_ON': JSON.stringify(BUILT_ON) },
  css: {
    modules: {
      localsConvention: 'camelCaseOnly',
      generateScopedName: mode === 'production' ? '[local]_[hash:base64:5]' : '[name]__[local]__[hash:base64:4]',
    },
  },
  server: { port: 5320, strictPort: true },
  preview: { port: 4320, strictPort: true },
  /* The manifest tells the prerender which stylesheets a lazy page needs up front. */
  build: { target: 'baseline-widely-available', manifest: true },
  test: {
    ...testing('small'),
    include: ['tests/**/*.test.{ts,tsx}'],
    environment: 'node',
    coverage: {
      include: ['src/**/*.{ts,tsx}', 'worker/**/*.ts'],
      reporter: ['text', 'html'],
      // Checked when a test fails too, so a run that only quarantined tests fail still gates on it (@althar/testing).
      reportOnFailure: true,
      // Below the repository's 90%: the tests render each page as the prerender does, in Node, so what only runs in a
      // browser (the frame loops, the canvases, the sun's WebGL, the enterprise page's 3D scene) is unmeasured. Raised
      // as that is tested, never lowered.
      thresholds: { lines: 50, branches: 41 },
    },
  },
}))
