/*
 * An agent as the scripted tests run it: the registry's entry, its commands pointed at the pinned copy as Althar
 * points them at a copy it found (`usingLocated`), started as the runtime starts it (its launch, its environment
 * without the person's own tools, its session's environment), in a home and a repository made for one run and thrown
 * away after. The runner's own environment is cut down first, so nothing started from here sees the person's home,
 * their sign-ins or a key.
 */
import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { Transport } from '../../src/connection/agentConnection'
import { usingLocated } from '../../src/programs/installs'
import { type AgentDefinition, type AgentId, agents, type SessionOptions } from '../../src/registry/registry'
import { install, type Installed } from './install'
import { type StandIn, standIns } from './standIns'

/** What of the runner's own environment stays: what finds programs and says how to print, and the way out to the network. */
const KEPT =
  /^(PATH|USER|LOGNAME|SHELL|LANG|LANGUAGE|LC_[A-Z_]+|TERM|TZ|TMPDIR|TMP|TEMP|((HTTPS?|NO|ALL)_PROXY)|((https?|no|all)_proxy)|ALTHAR_NODE|ALTHAR_SCRIPTED_TRACE|CI)$/

/** The folders a home has, named to everything that looks for them, so none falls back to the person's. */
const homeEnvironment = (home: string): Readonly<Record<string, string>> => ({
  HOME: home,
  USERPROFILE: home,
  XDG_CONFIG_HOME: join(home, '.config'),
  XDG_DATA_HOME: join(home, '.local', 'share'),
  XDG_STATE_HOME: join(home, '.local', 'state'),
  XDG_CACHE_HOME: join(home, '.cache'),
  // No session bus of the person's is found from here, so no keyring either.
  XDG_RUNTIME_DIR: join(home, '.run'),
})

/**
 * Cuts the runner's own environment down to what a child may inherit, and gives it a home that isn't the person's:
 * once, before anything is started. A child inherits Althar's allowlist of it (`processes/process.ts`), which lets
 * code-host tokens, a home and its XDG folders through, so none of those may still be the person's by then.
 */
export const leaveThePersonsEnvironment = (): string => {
  for (const name of Object.keys(process.env)) if (!KEPT.test(name)) delete process.env[name]
  const home = mkdtempSync(join(tmpdir(), 'althar-scripted-home-'))
  Object.assign(process.env, homeEnvironment(home))
  // The stand-in is on this computer: no proxy stands between it and the agent.
  for (const name of ['NO_PROXY', 'no_proxy'])
    process.env[name] = [...new Set(['127.0.0.1', 'localhost', ...(process.env[name] ?? '').split(',')])]
      .filter((part) => part !== '')
      .join(',')
  return home
}

/** The Node the bundled adapters run on: Althar's own where it is named, else the one on the PATH (this may run on Bun). */
export const node = (): string => {
  if (process.env.ALTHAR_NODE !== undefined && process.env.ALTHAR_NODE !== '') return process.env.ALTHAR_NODE
  try {
    return execFileSync('node', ['-p', 'process.execPath'], { encoding: 'utf8' }).trim()
  } catch {
    return process.execPath
  }
}

export interface Subject {
  readonly id: AgentId
  /** The registry's entry, its commands pointed at the pinned copy. */
  readonly definition: AgentDefinition
  readonly standIn: StandIn
  readonly installed: Installed
}

/** The agent at its pinned version, installed where it isn't yet; undefined for one with no stand-in. */
export const subjectOf = async (id: AgentId): Promise<Subject | undefined> => {
  const standIn = standIns[id]
  if (standIn === undefined) return undefined
  const installed = await install(agents[id], standIn.pin)
  // As a copy Althar downloaded: by its full path. One installed with npm is a Node script, which finds its Node beside it.
  const whose = standIn.pin.from === 'npm' ? 'theirs' : 'althar'
  return { id, standIn, installed, definition: usingLocated(agents[id], () => ({ command: installed.command, whose })) }
}

/** A home and a repository for one run. */
export interface Place {
  readonly home: string
  readonly repository: string
  /** What the agent's environment says of the home, and what its settings need beside. */
  readonly env: Readonly<Record<string, string>>
  readonly remove: () => void
}

const git = (cwd: string, ...args: ReadonlyArray<string>) =>
  execFileSync('git', [...args], {
    cwd,
    env: {
      ...process.env,
      GIT_AUTHOR_NAME: 'Althar',
      GIT_AUTHOR_EMAIL: 'test@althar.test',
      GIT_COMMITTER_NAME: 'Althar',
      GIT_COMMITTER_EMAIL: 'test@althar.test',
      GIT_CONFIG_GLOBAL: '/dev/null',
      GIT_CONFIG_NOSYSTEM: '1',
    },
  })
    .toString()
    .trim()

/** What a repository's working folder has changed, added or removed since its last commit, each file a line. */
export const changedIn = (repository: string): ReadonlyArray<string> =>
  git(repository, 'status', '--porcelain', '--untracked-files=all')
    .split('\n')
    .filter((line) => line !== '')

/** A fresh home, settled so the agent's provider is the stand-in at `url`, and a fresh repository with one commit. */
export const placeFor = (subject: Subject, url: string): Place => {
  const root = mkdtempSync(join(tmpdir(), `althar-scripted-${subject.id}-`))
  const home = join(root, 'home')
  const repository = join(root, 'repository')
  for (const folder of [home, join(home, '.run'), repository]) mkdirSync(folder, { recursive: true })
  git(repository, 'init', '-q', '-b', 'main')
  writeFileSync(join(repository, 'README.md'), '# Fixture\n')
  git(repository, 'add', '.')
  git(repository, 'commit', '-q', '-m', 'Fixture')
  const { home: own } = subject.definition
  const env = {
    ...homeEnvironment(home),
    // Its own folder, as an account's home names it (ADR-012), inside this one.
    [own.variable]: own.usual({}, home),
    ...subject.standIn.settle(home, url),
  }
  return { home, repository, env, remove: () => rmSync(root, { recursive: true, force: true, maxRetries: 3 }) }
}

/** What the runtime adds to every agent's environment (`agentGit`, its `store/instance/config.ts`), said again here: this package is below it. */
const agentGit = {
  GIT_CONFIG_COUNT: '1',
  GIT_CONFIG_KEY_0: 'branch.autoSetupMerge',
  GIT_CONFIG_VALUE_0: 'false',
  GIT_TERMINAL_PROMPT: '0',
}

/**
 * The agent's process as the runtime starts one for a session (its `agents` in `store/instance/config.ts`): the
 * registry's launch, without the person's own tools, with what its session's options add, and the home's environment
 * last, as an account's is.
 */
export const transportFor = (subject: Subject, place: Place, options: SessionOptions = {}): Transport => {
  const { definition } = subject
  const spec = definition.launch(node())
  const own =
    definition.withoutOwnTools?.({ env: { ...process.env, ...place.env }, homeDir: place.home, cwd: place.repository, inSandbox: false }) ??
    {}
  return {
    _tag: 'Process',
    spec: {
      ...spec,
      env: { ...spec.env, ...agentGit, ...own, ...definition.sessionEnv?.({ ...spec.env, ...own }, options), ...place.env },
    },
    cwd: place.repository,
  }
}
