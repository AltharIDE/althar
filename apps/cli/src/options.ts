/*
 * The command line: which folder to open, the task to start, the agent to
 * start it on, and where the profile and worktrees live.
 */

export interface Options {
  readonly folder: string
  readonly task: string
  readonly agent: string
  readonly model?: string
  readonly profile: string
  readonly worktrees: string
}

export const USAGE = `Usage: althar <folder> --task "<title>" [--agent claude-code|codex|opencode] [--model <id>]
                 [--profile <dir>] [--worktrees <dir>]

Opens <folder> as a project, starts the task in a worktree of its own, and
starts its agent. Then type to talk to the agent; /help lists the commands.`

import { chosenWorktrees, defaultProfile, defaultWorktrees, worktreesFrom } from '@althar/runtime/locations'

export { defaultProfile, defaultWorktrees }

/**
 * Where new tasks' folders go for a profile, as the app has it: ALTHAR_WORKTREES, else the folder chosen in the app's Settings for that
 * profile where it can be used now, else the default. Asked once the profile is known, --profile's or the default.
 */
export const taskFoldersFor =
  (env: NodeJS.ProcessEnv) =>
  (profile: string): string =>
    worktreesFrom(env, chosenWorktrees(profile), defaultWorktrees({})).folder

/** The worktrees given, or where they go for the profile chosen. */
export type WorktreesDefault = string | ((profile: string) => string)
export const worktreesOf = (given: WorktreesDefault, profile: string) => (typeof given === 'string' ? given : given(profile))

/** Reads the arguments, or says what is wrong with them. */
export const parseOptions = (
  args: ReadonlyArray<string>,
  defaults: { readonly profile: string; readonly worktrees: WorktreesDefault },
): { readonly options: Options } | { readonly error: string } => {
  const flags = new Map<string, string>()
  const positional: Array<string> = []
  for (let index = 0; index < args.length; index += 1) {
    const arg = args[index] ?? ''
    if (arg.startsWith('--')) {
      const value = args[index + 1]
      if (value === undefined || value.startsWith('--')) return { error: `${arg} needs a value.` }
      flags.set(arg.slice(2), value)
      index += 1
    } else {
      positional.push(arg)
    }
  }
  const unknown = [...flags.keys()].find((flag) => !['task', 'agent', 'model', 'profile', 'worktrees'].includes(flag))
  if (unknown !== undefined) return { error: `There is no --${unknown} option.` }
  const [folder, ...extra] = positional
  if (folder === undefined) return { error: 'Name the folder to open.' }
  if (extra.length > 0) return { error: `One folder at a time; also got ${extra.join(', ')}.` }
  const task = flags.get('task')
  if (task === undefined || task.trim() === '') return { error: 'Give the task a title with --task.' }
  const model = flags.get('model')
  const profile = flags.get('profile') ?? defaults.profile
  return {
    options: {
      folder,
      task: task.trim(),
      agent: flags.get('agent') ?? 'claude-code',
      ...(model === undefined ? {} : { model }),
      profile,
      worktrees: flags.get('worktrees') ?? worktreesOf(defaults.worktrees, profile),
    },
  }
}
