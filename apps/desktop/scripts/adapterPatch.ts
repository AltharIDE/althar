import { execFileSync } from 'node:child_process'
import { existsSync, readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

/*
 * The packages the repository patches (its `patches/`, applied by bun) that
 * the packaged app ships: Claude Code's adapter, so a refusal of a permission
 * says why in the refused call's own result, and node-pty, so closing a
 * terminal on Windows never kills a process by a pid that may be another's by
 * then. The packaged app's are npm's, which knows nothing of bun's patches, so
 * packaging applies the same patch to its copy, and checks that it took.
 */

/** A package the repository patches, and how a copy of it is known to be patched. */
export interface Patched {
  /** Its name on npm. */
  readonly name: string
  /** What it is, as a sentence says it. */
  readonly what: string
  /** The files the patch changes, from the package's folder. */
  readonly files: ReadonlyArray<string>
  /** A line the patch adds to each of them. */
  readonly marker: string
}

export const CLAUDE_ADAPTER_PATCH: Patched = {
  name: '@agentclientprotocol/claude-agent-acp',
  what: 'the Claude adapter',
  files: [join('dist', 'permissions', 'response.js')],
  marker: 'Althar: a refusal says why',
}

export const NODE_PTY_PATCH: Patched = {
  name: 'node-pty',
  what: 'node-pty',
  files: [join('lib', 'windowsPtyAgent.js'), join('lib', 'conpty_console_list_agent.js')],
  marker: 'Althar: nothing is killed by a pid once the console has closed',
}

/** The repository's patch for the package at this version. */
export const patchFor = (repository: string, patched: Patched, version: string | undefined) => {
  if (version === undefined) throw new Error(`The app does not depend on ${patched.what}, so there is nothing to patch`)
  return join(repository, 'patches', `${patched.name.replaceAll('/', '%2F')}@${version}.patch`)
}

/** Fails unless the package in this folder has the patch. */
export const assertPatched = (folder: string, patched: Patched) => {
  for (const name of patched.files) {
    const file = join(folder, name)
    if (!existsSync(file)) throw new Error(`${patched.what} has no ${file}`)
    if (!readFileSync(file, 'utf8').includes(patched.marker))
      throw new Error(`${patched.what} at ${folder} is not patched: ${file} lacks “${patched.marker}”`)
  }
}

/**
 * Applies the patch to the package in this folder. Git is kept from finding
 * a repository above it: inside one, as the staged app is under
 * apps/desktop/out, `git apply` takes the patch's paths from that
 * repository's top, skips every file outside the folder it runs in, and
 * still succeeds, leaving the package as it was.
 */
export const applyPatch = (folder: string, patch: string, patched: Patched) => {
  if (!existsSync(patch)) throw new Error(`There is no patch for ${patched.what} at ${patch}: make it again for this version`)
  const env: NodeJS.ProcessEnv = { ...process.env, GIT_CEILING_DIRECTORIES: dirname(folder) }
  delete env.GIT_DIR
  delete env.GIT_WORK_TREE
  execFileSync('git', ['apply', patch], { cwd: folder, stdio: 'inherit', env })
  assertPatched(folder, patched)
}
