import { defineConfig } from 'vite-plus'

/*
 * Workspace-wide lint, format and staged-file checks. Vite+ applies the root
 * `lint` and `fmt` blocks to every package, from wherever `vp check` runs;
 * each package keeps its own vite.config.ts for Vite, Vitest and CSS modules.
 */
export default defineConfig({
  lint: {
    ignorePatterns: [
      '**/dist/**',
      '**/.ssr/**',
      '**/coverage/**',
      '**/playwright-report/**',
      '**/test-results/**',
      '**/storybook-static/**',
      // The native app's vendored crates, as published with our patches (apps/native/vendor/README.md).
      'apps/native/vendor/**',
      // Snippets the native kit's highlighter is held to: code as people write it, not code of ours.
      'apps/native/crates/kit/tests/syntax/**',
    ],
    plugins: ['typescript', 'unicorn', 'oxc', 'react', 'jsx-a11y', 'import'],
    jsPlugins: ['./lint/althar.js'],
    options: { typeAware: true, typeCheck: true },
    rules: {
      'no-console': ['error', { allow: ['warn', 'error'] }],
      'react/rules-of-hooks': 'error',
      'react/exhaustive-deps': 'error',
    },
    overrides: [
      /* The runtime and the packages it uses read the time and wait only through Effect's Clock (lint/clock.js). */
      {
        files: ['packages/{runtime,domain,contracts,access,persistence-sqlite,provider-adapters,connectors,transport-node}/src/**'],
        rules: { 'althar/one-clock': 'error' },
      },
      /* But the fake agent, which runs outside any effect, as a process of its own too, and times what a test asks of it. */
      {
        files: ['packages/provider-adapters/src/testing/**'],
        rules: { 'althar/one-clock': 'off' },
      },
      /* The runtime and the agent adapters remove files and folders only through cleanUp and removeFully (lint/removal.js). */
      {
        files: ['packages/{runtime,provider-adapters}/src/**'],
        rules: { 'althar/one-removal': 'error' },
      },
      /* But where those two are made, and the fake agent, whose scratch files are a test's. */
      {
        files: ['packages/provider-adapters/src/processes/removal.ts', 'packages/provider-adapters/src/testing/**'],
        rules: { 'althar/one-removal': 'off' },
      },
      /* The runtime, what it runs, and the app's main process start no process and copy no folder synchronously (lint/thread.js). */
      {
        files: [
          'packages/{runtime,domain,contracts,access,persistence-sqlite,provider-adapters,connectors,skills,transport-node}/src/**',
          'apps/desktop/src/{main,preload,runtime,speech,logs}/**',
        ],
        rules: { 'althar/off-the-thread': 'error' },
      },
      /* But the fake agent and the fake services, which run beside a test, never in the app. */
      {
        files: ['packages/{provider-adapters,connectors}/src/testing/**'],
        rules: { 'althar/off-the-thread': 'off' },
      },
      /*
       * The runtime's modules import one way (packages/runtime/ARCHITECTURE.md, "Where a file goes"): never in a cycle of
       * values, never up its layers (lint/layers.js, packages/runtime/layers.js), each name from the file that makes it
       * (lint/exports.js), and a type as a type, so an import that only names one loads nothing.
       */
      {
        files: ['packages/runtime/src/**'],
        rules: {
          'import/no-cycle': ['error', { ignoreTypes: true }],
          'althar/layers': 'error',
          'althar/exported-where-made': 'error',
          'typescript/consistent-type-imports': ['error', { fixStyle: 'inline-type-imports' }],
          'typescript/no-import-type-side-effects': 'error',
        },
      },
      /* The runtime asks a code host's adapter what differs between hosts, never compares a host's name (lint/hosts.js). */
      {
        files: ['packages/runtime/src/**'],
        rules: { 'althar/no-host-names': 'error' },
      },
      /* The runtime asks an agent's strategy, or the person's agent's keeper, what differs between agents, never compares its id (lint/agents.js). */
      {
        files: ['packages/runtime/src/**'],
        rules: { 'althar/no-agent-ids': 'error' },
      },
      /*
       * Every file and folder in a package is named in camelCase, a component's file after it in PascalCase, and no
       * package is flat: its src/ holds its entries and the folders its structure table names, none of more than
       * twenty files unless the table says why (docs/decisions/foundations.md, "How the code is laid out"; lint/names.js,
       * lint/structure.js, lint/tables.js). A package's table marked exempt is read by neither, until it is moved.
       */
      {
        files: ['packages/*/**', 'apps/*/**', 'brand/**', 'scripts/**'],
        rules: { 'althar/file-names': 'error', 'althar/structure': 'error' },
      },
      /*
       * The kit's modules import down its layers, and its areas of parts don't import each other (packages/ui/ARCHITECTURE.md,
       * "Layers"; lint/layers.js, packages/ui/layers.js).
       */
      {
        files: ['packages/ui/src/**'],
        rules: { 'althar/layers': 'error' },
      },
      /*
       * A call is made in its area, and the contract's protocol/api.ts and the runtime's api/api.ts only put the areas
       * together (lint/areas.js; AGENTS.md, "Where a change goes").
       */
      {
        files: ['packages/contracts/src/protocol/api.ts', 'packages/runtime/src/api/api.ts'],
        rules: { 'althar/calls-in-areas': 'error' },
      },
      /* Each call says its rules as it is made, never annotated on after (lint/areas.js; packages/contracts/src/api/rpc.ts). */
      {
        files: ['packages/contracts/src/api/**/*.ts'],
        excludeFiles: ['packages/contracts/src/api/rpc.ts'],
        rules: { 'althar/call-rules': 'error' },
      },
      /* A press in the window or the kit shows its result at once, never after a call answers, and so does a view model's intent (lint/press.js). */
      {
        files: ['apps/desktop/src/renderer/**/*.{ts,tsx}', 'packages/ui/src/**/*.tsx'],
        rules: { 'althar/press-at-once': 'error' },
      },
      /* A test takes its size's time, never one of its own (lint/budget.js). */
      {
        files: ['packages/*/tests/**/*.{ts,tsx}', 'apps/*/tests/**/*.{ts,tsx}', 'brand/tests/**/*.{ts,tsx}'],
        rules: { 'althar/test-time': 'error' },
      },
      /* But the tests of real agents and real accounts, run by hand with configs of their own, a benchmark run by hand, and @althar/testing's own, which test the budget. */
      {
        files: ['packages/provider-adapters/tests/agents/**', '**/tests/real/**', '**/openBenchMerged.test.ts', 'packages/testing/**'],
        rules: { 'althar/test-time': 'off' },
      },
      /* An end-to-end spec takes the budget's times, never sleeps, and presses each system's own keys (lint/budget.js, lint/keys.js). */
      {
        files: ['apps/desktop/e2e/**/*.ts', 'apps/desktop/playwright.config.ts'],
        rules: { 'althar/spec-time': 'error', 'althar/system-keys': 'error' },
      },
      /* But the specs that drive real agents or a machine of the person's own, run by hand, which take as long as those do. */
      {
        files: ['apps/desktop/e2e/{real,realTools,realArtifact,workerLab}.spec.ts'],
        rules: { 'althar/spec-time': 'off', 'althar/system-keys': 'off' },
      },
      /* No test or fixture rests on a date still to come (lint/dates.js). */
      {
        files: ['packages/*/tests/**/*.{ts,tsx}', 'apps/*/tests/**/*.{ts,tsx}', 'apps/*/e2e/**/*.ts', 'brand/tests/**/*.{ts,tsx}'],
        rules: { 'althar/no-future-dates': 'error' },
      },
      /* A task's status and the board's lanes are said in the kit's words wherever the window, the site or the kit shows them (lint/words.js). */
      {
        files: ['apps/*/src/**/*.{ts,tsx}', 'packages/ui/src/**/*.{ts,tsx}'],
        rules: { 'althar/status-words': 'error' },
      },
      /* But where those words are written. */
      {
        files: ['packages/ui/src/foundations/vocabularyText.ts'],
        rules: { 'althar/status-words': 'off' },
      },
      /* Every word the app and the kit show is read from the locale files, never written where it is shown (lint/worded.js). */
      {
        files: ['apps/desktop/src/**/*.{ts,tsx}', 'packages/ui/src/**/*.{ts,tsx}', 'packages/contracts/src/words/**/*.ts'],
        excludeFiles: ['packages/ui/src/**/*.stories.tsx', 'packages/ui/src/fixtures/**', 'packages/ui/src/storybook/**'],
        rules: { 'althar/worded': 'error' },
      },
    ],
  },
  fmt: {
    ignorePatterns: [
      '**/dist/**',
      '**/.ssr/**',
      '**/coverage/**',
      '**/*.html',
      'apps/**/*.css',
      '**/*.md',
      'bun.lock',
      // The old access rules' answers, written once on a single line; laid out, they would be several times the size.
      'packages/access/core/tests/vectors.json',
      // What the TypeScript answers, for the runtime's crates to answer the same (@althar/testing/vectors): one case a line.
      'apps/runtime/crates/*/tests/vectors/**',
      // And what it writes for them to read as they are built.
      'apps/runtime/crates/*/src/**/*.json',
      // What the Rust runtime owes, written by more than one hand at once: a word to a line, so their changes merge.
      'apps/runtime/owed.json',
      'apps/runtime/owedParts.json',
      // The tools agents are offered, for the Rust to serve (tests/agents/tools/toolCatalog.test.ts): one a line.
      'packages/runtime/tools.json',
      // What the native app's generators write and check as written (apps/native/scripts): laid out again, each `--check`
      // would call it stale.
      'apps/native/crates/store/tests/vectors/**',
      'apps/native/crates/store/src/wire/shapes.json',
      'apps/native/crates/words/tests/golden.json',
      'apps/native/crates/tokens/tests/chromium.json',
      'apps/native/crates/contract/tests/fixtures/*.json',
      'apps/native/crates/client/tests/refusals.json',
      'apps/native/crates/gallery/data/**',
      'apps/native/crates/window/src/features/news/data.json',
      'apps/native/crates/kit/tests/motion/golden.json',
      'apps/native/crates/kit/tests/qr/golden.json',
      'apps/native/crates/kit/tests/inline/*.json',
      // The kit's grammars and theme as apps/native/scripts/syntax.ts writes them from Shiki's, and the snippets its
      // golden is of, read as written.
      'apps/native/crates/kit/assets/syntax/**',
      'apps/native/crates/kit/tests/syntax/**',
      // The native app's vendored crates, as published with our patches (apps/native/vendor/README.md).
      'apps/native/vendor/**',
    ],
    semi: false,
    singleQuote: true,
    printWidth: 140,
  },
  /* Run by the pre-commit hook (.vite-hooks/pre-commit): format and lint what is staged, fixing what can be fixed. */
  staged: {
    '*.{js,mjs,cjs,ts,mts,tsx,json}': 'vp check --fix',
  },
})
