import { resolve } from 'node:path'

import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

/* Builds the docs prototype as one static page to share: vp build -c src/docs/prototype/vite.config.ts --outDir <somewhere>. */
export default defineConfig({
  root: resolve(import.meta.dirname, '../../..'),
  base: './',
  plugins: [react()],
  define: { 'import.meta.env.BUILT_ON': JSON.stringify(new Date().toISOString().slice(0, 10)) },
  css: { modules: { localsConvention: 'camelCaseOnly', generateScopedName: '[local]_[hash:base64:5]' } },
  build: { target: 'baseline-widely-available', rollupOptions: { input: resolve(import.meta.dirname, 'index.html') } },
})
