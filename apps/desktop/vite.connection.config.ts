import { defineConfig } from 'vite-plus'

import { nodeBuild } from './vite.node.config'

/* A workspace's connection, the utility process main starts for each window on a workspace, in a build of its own (vite.node.config.ts says why). */
export default defineConfig(({ mode }) => nodeBuild(mode, { 'connection/connection': 'src/connection/connection.ts' }))
