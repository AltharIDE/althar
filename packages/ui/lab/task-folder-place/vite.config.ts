import { fileURLToPath } from 'node:url'

import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite-plus'

/* Where task folders go, in Settings: one live page on the kit's real Settings screen. Prototype only; not part of the app. */
export default defineConfig({
  root: fileURLToPath(new URL('.', import.meta.url)),
  plugins: [react()],
  css: { modules: { localsConvention: 'camelCaseOnly', generateScopedName: '[name]__[local]__[hash:base64:4]' } },
  server: { port: 5394, strictPort: true, host: '0.0.0.0', fs: { allow: [fileURLToPath(new URL('../../../..', import.meta.url))] } },
})
