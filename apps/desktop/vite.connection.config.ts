import { defineConfig } from 'vite-plus'

import { nodeBuild } from './vite.node.config'

/* A home's connection, the utility process main starts for each window on a home, in a build of its own (vite.node.config.ts says why). */
export default defineConfig(({ mode }) => nodeBuild(mode, { 'connection/connection': 'src/connection/connection.ts' }))
