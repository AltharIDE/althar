import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite-plus'

/*
 * The homes lab: moving between homes in the same window, in three
 * directions, on the app's own screens and the kit (README.md).
 */
export default defineConfig({
  root: import.meta.dirname,
  plugins: [react()],
  css: { modules: { localsConvention: 'camelCaseOnly', generateScopedName: '[name]__[local]__[hash:base64:4]' } },
  server: { port: 6171, strictPort: true },
})
