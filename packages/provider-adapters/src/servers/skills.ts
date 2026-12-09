import { closeSync, constants, fstatSync, openSync, readdirSync, readSync } from 'node:fs'
import { join } from 'node:path'

/*
 * The person's own skills, passed through rather than managed: each agent
 * finds them where it always does, and Althar only says what it saw (DEV-188).
 * What each said was read from the real agents on 3 November 2026: Claude Code
 * through claude-agent-acp 0.100.0, Codex 0.165.0 through codex-acp 2.5.0, and
 * OpenCode 1.19.5 and 2.2.5. Read them again after upgrading any
 * (`tests/agents/skills.test.ts`, no model call).
 *
 * Both adapters read Althar as a JetBrains AIR client (`terminalOutputCapability`
 * says why), and tell an AIR client each skill's `SKILL.md` among its commands,
 * and Claude Code which one a call loads. OpenCode's ACP lists skills as plain
 * commands (1.x) or not at all (2.x), so what it can see is read from the
 * folders it reads (`skillFolders` in the registry).
 *
 * A load: Claude Code's `Skill` tool and OpenCode's `skill` tool say which.
 * Codex has no such thing: its model reads the file, by a read or a shell
 * command, and a `$name` the person typed reaches it without either. So a read
 * of a `SKILL.md` it listed is all there is to show of it (`threads.ts`).
 */

/** A skill an agent could see, by the name it goes by and its `SKILL.md`. */
export interface SeenSkill {
  readonly name: string
  readonly path: string
}

const fieldsOf = (value: unknown): Readonly<Record<string, unknown>> | undefined =>
  typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Readonly<Record<string, unknown>>) : undefined

const airOf = (meta: unknown) => fieldsOf(fieldsOf(fieldsOf(meta)?.jetbrains)?.air)

/** Codex's own, which it unpacks into its home: not the person's, nor the repository's. */
const AGENTS_OWN = /[/\\]skills[/\\]\.system[/\\]/

/**
 * The skills among an agent's commands, where it says which are: the name
 * without Codex's `$`. Undefined where none says so, as for an agent that
 * doesn't, whose commands say nothing of what it could see.
 */
export const skillsAmong = (
  commands: ReadonlyArray<{ readonly name: string; readonly _meta?: unknown }>,
): ReadonlyArray<SeenSkill> | undefined => {
  const seen = commands.flatMap((command) => {
    const path = airOf(command._meta)?.skillPath
    return typeof path === 'string' ? [{ name: command.name.replace(/^\$/, ''), path }] : []
  })
  return seen.length === 0 ? undefined : seen.filter((skill) => !AGENTS_OWN.test(skill.path))
}

/**
 * One of the commands an agent says it has, as the composer's `/` lists it (DEV-276): one of the person's skills, a skill
 * an MCP server offers (`server:skill`, as the agent names it), or a command of the agent's own.
 */
export interface AgentCommand {
  /** What the person picks it by, without the `/` or Codex's `$`. */
  readonly name: string
  /** How a message names it to this agent: `/name`, or Codex's `$name` for a skill. */
  readonly said: string
  /** What it does, in a line, where the agent says. */
  readonly description?: string
  /** A skill, rather than a command of the agent's own. */
  readonly skill: boolean
}

/**
 * Every command an agent says it has, skills and its own alike, as it names them: a skill where it says its file or that
 * it is one, or names it with Codex's `$`. Nothing of Althar's.
 */
export const commandsAmong = (
  commands: ReadonlyArray<{ readonly name: string; readonly description?: string | null; readonly _meta?: unknown }>,
): ReadonlyArray<AgentCommand> =>
  commands.flatMap((command) => {
    const name = command.name.replace(/^[$/]/, '').trim()
    if (name === '') return []
    const air = airOf(command._meta)
    const dollar = command.name.startsWith('$')
    const description = command.description?.trim()
    return [
      {
        name,
        said: dollar ? `$${name}` : `/${name}`,
        ...(description ? { description } : {}),
        skill: dollar || typeof air?.skillPath === 'string' || air?.kind === 'skill',
      },
    ]
  })

/** The skill a tool call says it loads: Claude Code's by its `_meta`; OpenCode's by its title, `name` in 1.x and `id` in 2.x. */
export const skillLoadedBy = (update: {
  readonly title?: string | null | undefined
  readonly rawInput?: unknown
  readonly _meta?: unknown
}): string | undefined => {
  const named = fieldsOf(airOf(update._meta)?.skill)?.name
  if (typeof named === 'string' && named !== '') return named
  if (update.title?.startsWith('Loaded skill: ') === true) return update.title.slice('Loaded skill: '.length)
  if (update.title !== 'skill') return undefined
  const input = fieldsOf(update.rawInput)
  const name = input?.name ?? input?.id
  return typeof name === 'string' && name !== '' ? name : undefined
}

/** A field of a `SKILL.md`'s frontmatter, on its one line, unquoted. */
const fieldIn = (skill: string, field: 'name' | 'description'): string | undefined => {
  const frontmatter = /^---\r?\n([\s\S]*?)\r?\n---/.exec(skill)?.[1]
  const value =
    frontmatter === undefined
      ? undefined
      : new RegExp(`^${field}:(.*)$`, 'm')
          .exec(frontmatter)?.[1]
          ?.trim()
          .replace(/^(["'])(.*)\1$/, '$2')
  return value === '' ? undefined : value
}

/** The name in a `SKILL.md`'s frontmatter, which an agent loads a skill by; without one, it loads none. */
const nameIn = (skill: string): string | undefined => fieldIn(skill, 'name')

/** More than a frontmatter's `name` and `description` come to, as it is at the top of the file. */
const TOP_OF_A_SKILL = 64 * 1024

/**
 * The top of a `SKILL.md`, if it is a file: a checkout decides what is there, and a link to a
 * device or a pipe would hold up the runtime, which reads it synchronously, for good. A link
 * to a file is how a dotfiles manager keeps a person's, and what an agent would read.
 */
const topOf = (path: string): string | undefined => {
  // Not held up opening a pipe. Windows has neither that flag nor those pipes.
  const file = openSync(path, constants.O_RDONLY | (constants.O_NONBLOCK ?? 0))
  try {
    if (!fstatSync(file).isFile()) return undefined
    const top = Buffer.alloc(TOP_OF_A_SKILL)
    return top.toString('utf8', 0, readSync(file, top, 0, TOP_OF_A_SKILL, 0))
  } finally {
    closeSync(file)
  }
}

/** The skills in these folders, each a folder with a `SKILL.md` in it: the first of a name, as folders may repeat one. */
export const skillsIn = (folders: ReadonlyArray<string>): ReadonlyArray<SeenSkill> =>
  foundIn(folders).map(({ name, path }) => ({ name, path }))

/**
 * The skills in these folders as the composer's `/` lists them before the agent says what it has: each named to it as its
 * commands are, or with `$` where it names skills so (`AgentStrategy.skillsSaidBy`).
 */
export const skillsFoundIn = (folders: ReadonlyArray<string>, saidBy: '/' | '$' = '/'): ReadonlyArray<AgentCommand> =>
  foundIn(folders).map(({ name, description }) => ({
    name,
    said: `${saidBy}${name}`,
    ...(description === undefined ? {} : { description }),
    skill: true,
  }))

const foundIn = (folders: ReadonlyArray<string>): ReadonlyArray<SeenSkill & { readonly description?: string }> => {
  const found = new Map<string, SeenSkill & { readonly description?: string }>()
  for (const folder of folders) {
    let names: ReadonlyArray<string>
    try {
      names = readdirSync(folder)
    } catch {
      continue
    }
    for (const entry of names) {
      const path = join(folder, entry, 'SKILL.md')
      try {
        const top = topOf(path)
        const name = top === undefined ? undefined : nameIn(top)
        const description = top === undefined ? undefined : fieldIn(top, 'description')
        if (name !== undefined && !found.has(name)) found.set(name, { name, path, ...(description === undefined ? {} : { description }) })
      } catch {
        // Not a skill: a file, or a folder with none in it.
      }
    }
  }
  return [...found.values()]
}
