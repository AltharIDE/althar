import { defineConfig } from 'vite-plus'

import { nodeBuild } from './vite.node.config'

/*
 * The main process, in a build of its own (vite.node.config.ts says why): it
 * starts from a file that keeps V8's compiled code first, then loads the rest
 * (startup/compileCache.ts).
 */
export default defineConfig(({ mode }) => nodeBuild(mode, { 'main/main': 'src/main/boot.ts' }))
