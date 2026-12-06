import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite-plus'

/*
 * The relay lab: Reach this computer from anywhere, for the slim account (signing
 * in gives the relay, free), in three directions, on the app's own Settings and
 * the kit, with the phone beside it (README.md).
 */
export default defineConfig({
  root: import.meta.dirname,
  plugins: [react()],
  css: { modules: { localsConvention: 'camelCaseOnly', generateScopedName: '[name]__[local]__[hash:base64:4]' } },
  server: { host: true, port: 6174, strictPort: true },
})
