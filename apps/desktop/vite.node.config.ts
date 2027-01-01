import { builtinModules } from 'node:module'

import { defineConfig, loadEnv, type ViteUserConfig } from 'vite-plus'

import { oneByte } from './scripts/oneByte'
import bundled from '../../packages/runtime/bundledApps.json' with { type: 'json' }

/*
 * The parts that run on Electron's Node, as ES modules: the runtime's utility
 * process, dictation's speech process and the computer's worker here, and the
 * main process (vite.main.config.ts) and a workspace's connection
 * (vite.connection.config.ts) each in a build of its own. Everything is
 * inlined but Electron and Node's own modules, since Node can't run the
 * workspace's TypeScript as it is. The agent adapters stay packages: they run
 * as processes of their own. So does sherpa-onnx, a native addon that finds
 * its binaries beside it in node_modules, as node-pty, the terminals'
 * pseudo-terminals, does, and electron-updater, whose CommonJS shared a
 * chunk with the runtime's process when main was built with it.
 *
 * A process reads whole every chunk its entry imports: its text stays in V8's
 * heap and every module in it runs. Built with the runtime, main shared a chunk
 * with it and carried the runtime's code it never called, about two thirds of
 * what it loaded, and a workspace's connection did the same. And every chunk is
 * written in ASCII and without JSDoc: one character past Latin-1 (a ’ or a …)
 * makes V8 keep a chunk's whole text at two bytes a character, and the source
 * maps keep the comments.
 */
/** PostHog's project key and host for usage data (src/main/diagnostics/usageData.ts), for a packaged build; empty for any other. */
const usageFor = (mode: string) => {
  const env = mode === 'package' ? loadEnv(mode, import.meta.dirname, 'ALTHAR_POSTHOG_') : {}
  return { key: env.ALTHAR_POSTHOG_KEY ?? '', host: env.ALTHAR_POSTHOG_HOST ?? '' }
}

/**
 * The public ids of Althar's own apps on code hosts and trackers, for their browser sign-in, from the environment or
 * apps/desktop/.env; the release workflow gives the repository variables of the same names. An empty one leaves its
 * service to gh's or glab's sign-in and a pasted token. None is a secret: each is in every build of the app.
 */
const signInFor = (mode: string) => {
  const env = loadEnv(mode, import.meta.dirname, 'ALTHAR_')
  return {
    github: env.ALTHAR_GITHUB_CLIENT_ID ?? '',
    githubApp: env.ALTHAR_GITHUB_APP ?? '',
    gitlab: env.ALTHAR_GITLAB_CLIENT_ID ?? '',
    linear: env.ALTHAR_LINEAR_CLIENT_ID ?? '',
    trello: env.ALTHAR_TRELLO_CLIENT_ID ?? '',
    // Copilot's own app, never the GitHub App sign-in's: its token is the OAuth app's, which Copilot takes. In the repository,
    // where the runtime in Rust reads it too.
    copilot: env.ALTHAR_COPILOT_CLIENT_ID || bundled.copilot,
  }
}

/**
 * The build of `input`, the entries of processes that may share chunks, in `mode` (`package` for a packaged build). Each
 * build's chunks go in dist/assets, which no build empties: a chunk of the same name in two is the same file.
 */
export const nodeBuild = (mode: string, input: Readonly<Record<string, string>>): ViteUserConfig => ({
  plugins: [oneByte()],
  define: {
    // A packaged build leaves out the end-to-end tests' hooks, such as the fake agents.
    __ALTHAR_TEST_HOOKS__: JSON.stringify(mode !== 'package'),
    // Only a packaged build is given PostHog's key, from the environment or apps/desktop/.env, so no other build sends usage data.
    __ALTHAR_USAGE__: JSON.stringify(usageFor(mode)),
    // Where reports go (src/main/report): the Worker's address and the mail's, as the build is given them; the environment can say otherwise at run time.
    __ALTHAR_REPORT_URL__: JSON.stringify(process.env.ALTHAR_REPORT_URL ?? ''),
    __ALTHAR_REPORT_EMAIL__: JSON.stringify(process.env.ALTHAR_REPORT_EMAIL ?? 'reports@althar.ai'),
    // Public application identity travels with the app; people signing in never have to configure an environment variable.
    __ALTHAR_SIGN_IN__: JSON.stringify(signInFor(mode)),
  },
  build: {
    ssr: true,
    outDir: 'dist',
    emptyOutDir: false,
    target: 'node24',
    sourcemap: true,
    rollupOptions: {
      input: { ...input },
      external: [
        'sharp',
        'electron',
        'sherpa-onnx-node',
        'node-pty',
        'electron-updater',
        '@trycua/cua-driver',
        ...builtinModules,
        ...builtinModules.map((name) => `node:${name}`),
      ],
      output: {
        format: 'es',
        entryFileNames: '[name].js',
        // What the processes share of the packages and their dependencies goes in one chunk. Left to itself, Rolldown can split
        // it into chunks that import each other, and one then runs before what it needs from the other is defined.
        codeSplitting: { groups: [{ name: 'shared', test: /node_modules|[\\/]packages[\\/]/, minShareCount: 2 }] },
        // A byte a character in V8's heap, and no JSDoc to keep there (above).
        charset: 'ascii',
        comments: { legal: true, annotation: false, jsdoc: false },
      },
    },
  },
  ssr: { noExternal: true, target: 'node' },
})

// The runtime starts from a file that keeps V8's compiled code first, then loads the rest (startup/compileCache.ts), as main does.
export default defineConfig(({ mode }) =>
  nodeBuild(mode, {
    'runtime/runtime': 'src/runtime/boot.ts',
    'speech/speech': 'src/speech/speech.ts',
    'computer/worker': 'src/computer/worker.ts',
    // What the native app runs for a report with no runtime to ask.
    'runtime/agents': 'src/main/report/agents.ts',
  }),
)
