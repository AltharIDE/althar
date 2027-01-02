import { existsSync, readFileSync } from 'node:fs'
import { dirname, isAbsolute, join, relative, sep } from 'node:path'

/*
 * Which runtime a package carries, by one input of its build, `ALTHAR_PACKAGE_RUNTIME`:
 *
 * - `rust`, or nothing: the runtime in Rust, which the app runs, with Node for the agents' adapters, dictation and the computer
 *   alone. What every release carries (docs/plans/native/runtime.md, R6);
 * - `node`: the TypeScript's bundle in its place, on the package's Node. The way back is a release made so;
 * - `both`: the two, of which the app runs the bundle.
 */

const CARRIED = ['node', 'both', 'rust'] as const
export type Carried = (typeof CARRIED)[number]

export const carriedIn = (env: Readonly<Record<string, string | undefined>>): Carried => {
  const asked = env.ALTHAR_PACKAGE_RUNTIME ?? ''
  const carried = CARRIED.find((one) => one === (asked === '' ? 'rust' : asked))
  if (carried === undefined) throw new Error(`ALTHAR_PACKAGE_RUNTIME is one of ${CARRIED.join(', ')}, not ${asked}.`)
  return carried
}

/** Where the runtime for a Mac's processor is, of those built apart (runtimeApart.ts). */
export const builtApart = (folder: string, arch: string) => join(folder, `${arch}.tar.gz`)

/**
 * Stops a package that would find no runtime only after all else is built: where it is told they were built apart (`ALTHAR_RUNTIMES`),
 * each is there, and not in `emptied`, the folder a package empties as it starts.
 */
export const assertApart = (env: Readonly<Record<string, string | undefined>>, arches: ReadonlyArray<string>, emptied: string) => {
  const folder = env.ALTHAR_RUNTIMES ?? ''
  if (folder === '' || carriedIn(env) === 'node') return
  const from = relative(emptied, folder)
  if (from !== '..' && !from.startsWith(`..${sep}`) && !isAbsolute(from))
    throw new Error(`The runtimes built apart are in ${folder}, which a package empties as it starts: put them outside ${emptied}.`)
  const missing = arches.filter((arch) => !existsSync(builtApart(folder, arch)))
  if (missing.length > 0) throw new Error(`No runtime for ${missing.join(' or ')} in ${folder}, where it was to be built apart.`)
}

/** What only the TypeScript runtime loads of the packages beside it: the runtime in Rust has terminals of its own. */
export const BUNDLES_OWN: ReadonlyArray<string> = ['node-pty']

/**
 * The public ids of Althar's own apps, for signing in through the browser: the build is given each in its environment and
 * keeps it, as the bundle's is (apps/desktop/vite.node.config.ts). None is a secret. Copilot's alone is in the repository
 * (packages/runtime/bundledApps.json), which every build has unless it is given another.
 */
export const APP_IDS: Readonly<Record<string, string>> = {
  ALTHAR_GITHUB_CLIENT_ID: "GitHub's sign-in in the browser",
  ALTHAR_GITHUB_APP: "the page that installs Althar's GitHub App",
  ALTHAR_GITLAB_CLIENT_ID: "GitLab's sign-in in the browser",
  ALTHAR_LINEAR_CLIENT_ID: "Linear's sign-in in the browser",
  ALTHAR_TRELLO_CLIENT_ID: "Trello's sign-in in the browser",
}

/** Those of `env` that the runtime in Rust keeps, Copilot's too where another than the repository's is given. */
export const idsIn = (env: Readonly<Record<string, string | undefined>>): Readonly<Record<string, string>> =>
  Object.fromEntries([...Object.keys(APP_IDS), 'ALTHAR_COPILOT_CLIENT_ID'].map((name) => [name, env[name] ?? '']))

/** What a runtime built in this environment lacks, a line for each id it isn't given; none where it has them all. */
export const lacking = (env: Readonly<Record<string, string | undefined>>): ReadonlyArray<string> =>
  Object.entries(APP_IDS)
    .filter(([name]) => (env[name] ?? '') === '')
    .map(([name, what]) => `The runtime in Rust is built without ${name}: it has no ${what.replace(/^the /, '')}.`)

/** A module a chunk names, imported as it starts or later. */
const NAMED = /(?:\bfrom|\bimport)\s*\(?\s*["'`](\.{1,2}\/[^"'`]+)["'`]/g

/** Every file of a build's that these entries of it load, themselves too, by its path in the build: what ships without the rest. */
export const reached = (dist: string, entries: ReadonlyArray<string>): ReadonlySet<string> => {
  const found = new Set<string>()
  const next = [...entries]
  for (let at = next.pop(); at !== undefined; at = next.pop()) {
    if (found.has(at)) continue
    found.add(at)
    for (const [, named = ''] of readFileSync(join(dist, at), 'utf8').matchAll(NAMED)) {
      const file = join(dist, dirname(at), named)
      // Words in a string can read as an import does.
      if (existsSync(file)) next.push(relative(dist, file).replaceAll('\\', '/'))
    }
  }
  return found
}
