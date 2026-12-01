import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite-plus'

// The worker-row prototype: the real load meter and its popover, with a switcher. Git-ignored (.git/info/exclude).
export default defineConfig({
  root: __dirname,
  plugins: [react()],
  css: { modules: { localsConvention: 'camelCaseOnly', generateScopedName: '[name]__[local]__[hash:base64:4]' } },
  server: { host: true, port: 5396, strictPort: true, fs: { allow: ['../../../..'] } },
})
