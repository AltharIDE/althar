import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite-plus'

/*
 * The account lab: your Althar account in Settings (profile, how you sign in,
 * signing out, deleting it), in three directions, on the app's own Settings
 * and the kit (README.md).
 */
export default defineConfig({
  root: import.meta.dirname,
  plugins: [react()],
  css: { modules: { localsConvention: 'camelCaseOnly', generateScopedName: '[name]__[local]__[hash:base64:4]' } },
  server: { host: true, port: 6173, strictPort: true },
})
