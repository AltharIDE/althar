/*
 * The sandbox's two lists, grouped by what each entry is for, the same way every time.
 *
 * A command is grouped by the program it runs: past variables set before it (`CI=1 vitest`), its path
 * (`$HOME/.cargo/bin/cargo`, `./gradlew`), and the runners that start another program (`bunx`, `npx`, `bundle exec`,
 * `env`), a package script by its name (`npm run test`) and a script file by its own (`node scripts/e2e.ts`). Known
 * programs have a group, some by what they're asked to do (`cargo test`, `cargo run`, `cargo fetch`); an unknown one goes
 * in Other. A site is grouped by who runs it, the longest known name it ends with winning (so Playwright's downloads
 * on Microsoft's servers are Playwright's); an unknown one by its own domain where it has more than one, else in Other.
 *
 * Groups come in one order whatever is added, and each one's entries are sorted, a program's or a domain's together, so
 * adding one never moves the rest. Every entry is in exactly one group.
 */

import { words } from '@althar/words'

import { device } from '../../shared/words/device'

export interface Group {
  readonly name: string
  readonly items: ReadonlyArray<string>
}

/** The group of what acts on the computer itself, kept by this name and shown by the system's: This Mac, This PC, This computer. */
const THIS_COMPUTER = 'This computer'

/**
 * A group's name as it shows. The groups are kept by their English names, which also sort and match them; a site's
 * group named by its owner or its domain shows as it is.
 */
export const groupName = (name: string): string => {
  if (name === THIS_COMPUTER) return device.This
  const names: Readonly<Record<string, string>> = words.app.settings.sandboxGroups
  return Object.hasOwn(names, name) ? names[name]! : name
}

/* ---- commands ----------------------------------------------------------------------------------------------------- */

export const COMMAND_GROUPS = [
  'Tests',
  'Servers and apps',
  'Builds and packages',
  'Apple and Android',
  'Git',
  THIS_COMPUTER,
  'Other',
] as const
export type CommandGroup = (typeof COMMAND_GROUPS)[number]

/** A package manager's own word: `npm test` tests, `yarn dev` serves, `npm install` builds. */
const packageManager = (next: string): CommandGroup =>
  next === 'test' ? 'Tests' : ['start', 'dev', 'serve', 'preview'].includes(next) ? 'Servers and apps' : 'Builds and packages'

/** Programs by the group they're in, or by what they're asked to do first. */
const PROGRAMS: Record<string, CommandGroup | ((next: string) => CommandGroup)> = {
  vitest: 'Tests',
  jest: 'Tests',
  playwright: 'Tests',
  mocha: 'Tests',
  ava: 'Tests',
  cypress: 'Tests',
  pytest: 'Tests',
  vite: (next) => (next === 'build' ? 'Builds and packages' : 'Servers and apps'),
  vp: (next) => (next === 'test' ? 'Tests' : next === 'build' ? 'Builds and packages' : 'Servers and apps'),
  next: (next) => (next === 'build' ? 'Builds and packages' : 'Servers and apps'),
  nuxt: (next) => (next === 'build' ? 'Builds and packages' : 'Servers and apps'),
  astro: (next) => (next === 'build' ? 'Builds and packages' : 'Servers and apps'),
  remix: (next) => (next === 'build' ? 'Builds and packages' : 'Servers and apps'),
  storybook: (next) => (next === 'build' ? 'Builds and packages' : 'Servers and apps'),
  webpack: (next) => (next === 'serve' ? 'Servers and apps' : 'Builds and packages'),
  'webpack-dev-server': 'Servers and apps',
  'react-scripts': (next) => (next === 'test' ? 'Tests' : next === 'build' ? 'Builds and packages' : 'Servers and apps'),
  wrangler: (next) => (next === 'deploy' || next === 'publish' ? 'Builds and packages' : 'Servers and apps'),
  electron: 'Servers and apps',
  docker: 'Servers and apps',
  'docker-compose': 'Servers and apps',
  deno: 'Servers and apps',
  cargo: (next) => (next === 'test' || next === 'bench' ? 'Tests' : next === 'run' ? 'Servers and apps' : 'Builds and packages'),
  go: (next) => (next === 'test' ? 'Tests' : next === 'run' ? 'Servers and apps' : 'Builds and packages'),
  swift: (next) => (next === 'test' ? 'Tests' : 'Builds and packages'),
  npm: (next) => packageManager(next),
  pnpm: (next) => packageManager(next),
  yarn: (next) => packageManager(next),
  bun: (next) => packageManager(next),
  pip: 'Builds and packages',
  uv: 'Builds and packages',
  make: 'Builds and packages',
  tsc: 'Builds and packages',
  brew: 'Builds and packages',
  xcrun: 'Apple and Android',
  xcodebuild: 'Apple and Android',
  simctl: 'Apple and Android',
  pod: 'Apple and Android',
  fastlane: 'Apple and Android',
  security: 'Apple and Android',
  codesign: 'Apple and Android',
  emulator: 'Apple and Android',
  adb: 'Apple and Android',
  gradle: 'Apple and Android',
  gradlew: 'Apple and Android',
  expo: 'Apple and Android',
  eas: 'Apple and Android',
  'react-native': 'Apple and Android',
  git: 'Git',
  gh: 'Git',
  open: THIS_COMPUTER,
  osascript: THIS_COMPUTER,
  ps: THIS_COMPUTER,
  env: THIS_COMPUTER,
  rm: THIS_COMPUTER,
  kill: THIS_COMPUTER,
  pkill: THIS_COMPUTER,
  lsof: THIS_COMPUTER,
  defaults: THIS_COMPUTER,
  launchctl: THIS_COMPUTER,
  caffeinate: THIS_COMPUTER,
  pbcopy: THIS_COMPUTER,
  pbpaste: THIS_COMPUTER,
}

/** Runners that start the program named after them, with the flags they take before it. */
const RUNNERS: Record<string, number> = { bunx: 1, npx: 1, pnpx: 1, uvx: 1 }
/** Two-word runners: `bundle exec vite` runs vite. */
const RUNNER_PAIRS = new Set(['bundle exec', 'bun x', 'pnpm dlx', 'pnpm exec', 'yarn dlx', 'npm exec', 'poetry run', 'uv run', 'pipx run'])
/** Package managers' script runs: `npm run test` runs the script test. */
const SCRIPT_RUNS = new Set(['npm run', 'pnpm run', 'yarn run', 'bun run'])
/** Programs that run a file: `node scripts/e2e.ts` is about e2e. */
const FILE_RUNNERS = new Set(['node', 'tsx', 'ts-node', 'python', 'python3', 'ruby', 'deno run', 'bun'])

const scriptGroup = (name: string): CommandGroup =>
  /test|e2e|spec|bench/.test(name)
    ? 'Tests'
    : /build|bundle|compile|package|install|prebuild/.test(name)
      ? 'Builds and packages'
      : 'Servers and apps'

const isVariable = (word: string) => /^[A-Za-z_][A-Za-z0-9_]*=/.test(word)
const baseName = (word: string) => word.slice(word.lastIndexOf('/') + 1)
/** Flags that take the word after them: `env -u NAME`, `npx -p pkg`. */
const TAKES_ONE = new Set(['-u', '-C', '-S', '-p', '--package', '--unset', '--chdir'])

/** The words after a runner's own flags and variables. */
const pastFlags = (words: ReadonlyArray<string>): ReadonlyArray<string> => {
  let at = 0
  while (at < words.length && (words[at]!.startsWith('-') || isVariable(words[at]!))) at += TAKES_ONE.has(words[at]!) ? 2 : 1
  return words.slice(at)
}

/** What a command runs: its program, the word after it, and the script or file it runs where it runs one. */
export const programOf = (command: string): { readonly program: string; readonly next: string; readonly script?: string } => {
  let words: ReadonlyArray<string> = command.trim().split(/\s+/).filter(Boolean)
  // A runner starts the program after it, which may be a runner too, a few deep at most.
  for (let depth = 0; depth < 6; depth += 1) {
    while (words.length > 0 && isVariable(words[0]!)) words = words.slice(1)
    const first = baseName(words[0] ?? '')
    const pair = `${first} ${words[1] ?? ''}`
    const runs = first === 'env' || first in RUNNERS ? pastFlags(words.slice(1)) : RUNNER_PAIRS.has(pair) ? words.slice(2) : null
    if (runs !== null && runs.length > 0) {
      words = runs
      continue
    }
    if (SCRIPT_RUNS.has(pair) && words.length > 2) return { program: first, next: 'run', script: words[2]! }
    // A file run by its interpreter, or by itself (`./scripts/dev.sh`), is about what its path says.
    const by = FILE_RUNNERS.has(pair) ? 2 : FILE_RUNNERS.has(first) ? 1 : 0
    const file = words[by]
    if (by > 0 && file !== undefined && !file.startsWith('-') && /[./]/.test(file)) return { program: first, next: file, script: file }
    if (words[0]?.includes('/') === true && /\.(sh|js|mjs|cjs|ts|py|rb)$/.test(words[0]))
      return { program: first, next: words[1] ?? '', script: words[0] }
    return { program: first, next: words[1] ?? '' }
  }
  return { program: baseName(words[0] ?? ''), next: words[1] ?? '' }
}

/** The group a command goes in. */
export const commandGroupOf = (command: string): CommandGroup => {
  const { program, next, script } = programOf(command)
  if (script !== undefined) return scriptGroup(script)
  const known = PROGRAMS[program]
  if (known === undefined) return 'Other'
  return typeof known === 'function' ? known(next) : known
}

const byProgram = (a: string, b: string) => {
  const one = programOf(a)
  const other = programOf(b)
  return one.program.localeCompare(other.program) || a.localeCompare(b)
}

export const commandGroups = (commands: ReadonlyArray<string>): ReadonlyArray<Group> => {
  const groups = new Map<CommandGroup, string[]>()
  for (const one of new Set(commands)) {
    const name = commandGroupOf(one)
    groups.set(name, [...(groups.get(name) ?? []), one])
  }
  return COMMAND_GROUPS.flatMap((name) => {
    const items = groups.get(name)
    return items === undefined ? [] : [{ name, items: items.toSorted(byProgram) }]
  })
}

/* ---- sites -------------------------------------------------------------------------------------------------------- */

/** Who runs a site, by the name it ends with; the longest that fits wins. */
const OWNERS: ReadonlyArray<readonly [suffix: string, owner: string]> = [
  ['github.com', 'GitHub'],
  ['githubusercontent.com', 'GitHub'],
  ['githubassets.com', 'GitHub'],
  ['ghcr.io', 'GitHub'],
  ['npmjs.org', 'npm'],
  ['npmjs.com', 'npm'],
  ['yarnpkg.com', 'npm'],
  ['crates.io', 'Rust'],
  ['rust-lang.org', 'Rust'],
  ['rustup.rs', 'Rust'],
  ['playwright.dev', 'Playwright'],
  ['playwright.azureedge.net', 'Playwright'],
  ['playwright.download.prss.microsoft.com', 'Playwright'],
  ['nodejs.org', 'Node'],
  ['bun.sh', 'Bun'],
  ['pypi.org', 'Python'],
  ['pythonhosted.org', 'Python'],
  ['docker.io', 'Docker'],
  ['docker.com', 'Docker'],
  ['cocoapods.org', 'Apple'],
  ['apple.com', 'Apple'],
  ['expo.dev', 'Expo'],
  ['expo.io', 'Expo'],
  ['linear.app', 'Linear'],
  ['clickup.com', 'ClickUp'],
  ['trello.com', 'Trello'],
  ['atlassian.net', 'Jira'],
  ['atlassian.com', 'Jira'],
  ['gitlab.com', 'GitLab'],
  ['bitbucket.org', 'Bitbucket'],
  ['localhost', THIS_COMPUTER],
]

/** Names under which each customer has a domain of its own: `you.vercel.app` is yours, not Vercel's. */
const SHARED = new Set(['github.io', 'pages.dev', 'workers.dev', 'vercel.app', 'netlify.app', 'herokuapp.com', 'fly.dev', 'web.app'])
/** Two-part endings a country's domains have: `shop.example.co.uk`'s domain is `example.co.uk`. */
const SECOND_LEVEL = /^(co|com|org|net|ac|gov|edu|ne|or)\.[a-z]{2}$/

/** A site's own domain: its last two names, or three under a shared or a country's two-part ending. */
export const domainOf = (host: string): string => {
  const names = host.toLowerCase().replace(/^\*\./, '').replace(/\.$/, '').split('.')
  if (names.length <= 2 || /^\d+$/.test(names.at(-1) ?? '')) return names.join('.')
  const two = names.slice(-2).join('.')
  return SHARED.has(two) || SECOND_LEVEL.test(two) ? names.slice(-3).join('.') : two
}

/** Who runs a site, where it's one known; null for one that isn't. */
export const ownerOf = (host: string): string | null => {
  const name = host.toLowerCase().replace(/^\*\./, '').replace(/\.$/, '')
  if (/^\d{1,3}(\.\d{1,3}){3}$/.test(name)) return name.startsWith('127.') ? THIS_COMPUTER : null
  const fits = OWNERS.filter(([suffix]) => name === suffix || name.endsWith(`.${suffix}`))
  return fits.toSorted((a, b) => b[0].length - a[0].length)[0]?.[1] ?? null
}

const bySite = (a: string, b: string) => domainOf(a).localeCompare(domainOf(b)) || a.length - b.length || a.localeCompare(b)

export const siteGroups = (hosts: ReadonlyArray<string>): ReadonlyArray<Group> => {
  const owned = new Map<string, string[]>()
  const domains = new Map<string, string[]>()
  for (const one of new Set(hosts)) {
    const owner = ownerOf(one)
    if (owner !== null) owned.set(owner, [...(owned.get(owner) ?? []), one])
    else domains.set(domainOf(one), [...(domains.get(domainOf(one)) ?? []), one])
  }
  const other = [...domains.values()].filter((items) => items.length === 1).flat()
  const named = [...owned, ...[...domains].filter(([, items]) => items.length > 1)].toSorted(([a], [b]) =>
    a === THIS_COMPUTER ? 1 : b === THIS_COMPUTER ? -1 : a.localeCompare(b),
  )
  return [
    ...named.map(([name, items]) => ({ name, items: items.toSorted(bySite) })),
    ...(other.length === 0 ? [] : [{ name: 'Other', items: other.toSorted(bySite) }]),
  ]
}

/** Where a typed entry would go, for the add field to say before it's added. */
export const groupOfTyped = (list: 'commands' | 'hosts', value: string, all: ReadonlyArray<string>): string =>
  list === 'commands' ? commandGroupOf(value) : (siteGroups([...all, value]).find((group) => group.items.includes(value))?.name ?? 'Other')
