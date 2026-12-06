import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite-plus'

// The first-run sign-in prototype: the real welcome and Settings, with Althar's own account placed four ways, and a switcher.
export default defineConfig({
  root: __dirname,
  plugins: [react()],
  css: { modules: { localsConvention: 'camelCaseOnly', generateScopedName: '[name]__[local]__[hash:base64:4]' } },
  server: { host: true, port: 5417, strictPort: true, fs: { allow: ['../../../..'] } },
})
