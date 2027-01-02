/*
 * What a test tells the fake agent to do, turn by turn, so it never reads
 * what Althar wrote to know. A test gives each role the turns its sessions
 * take (`FakeAgentOptions.script`), and each prompt a session of that role is
 * given plays the next, whatever it says: the acts in order, then the turn's
 * end. Where a role has none yet, the fake plays as its markers say. What
 * each scripted turn was given, and what Althar answered each call, are kept
 * for the test, which asserts Althar's words itself where they are what it
 * tests; and `played` says where the script went otherwise than written.
 */

/** What one of Althar's tools is called with. */
export type ToolInput = Readonly<Record<string, unknown>>

/** What one of Althar's tools answered a call of the agent's, scripted or played from its markers, and whether it refused it. */
export interface Answered {
  readonly role: Role
  readonly call: string
  readonly answer: string
  readonly refused: boolean
}

/** One thing the fake agent does in a turn. */
export type Act =
  /** Says this. */
  | { readonly say: string }
  /** Says this as a model writes it: a few letters at a time, this many milliseconds apart. Stopped meanwhile, its turn ends so. */
  | { readonly writes: string; readonly every: number }
  /** Uses a tool of its own, titled so, as it reads a file: a step in the thread, which parts what it says around it. */
  | { readonly uses: string }
  /**
   * Calls one of Althar's tools with this input; or, where the call Althar tells the agent to make is what the test is
   * about, with what the test reads in the prompt the turn was given. `refused` where Althar is to refuse it. `asks`, it
   * asks for the call first as that agent's bridge does, and makes it only where Althar allows it: `codex`, as codex-acp
   * 2.13.0 asks for an MCP tool, kind `execute`, titled `althar: report_review`, its input `{ server, tool, arguments }`. `of`
   * is the person's own server the tool is of, by the name the session was given it by, where it isn't one of Althar's.
   */
  | {
      readonly call: string
      readonly input?: ToolInput | ((given: string) => ToolInput | Promise<ToolInput>)
      readonly refused?: true
      readonly asks?: 'codex'
      readonly of?: string
    }
  /**
   * Runs this shell command, asking first as Codex 0.169 asks through codex-acp 2.13.0 for a command it proposes a rule
   * for: allow, allow by that rule, or `cancel`, which ends its turn, and no `decline`, which Althar's patch of codex-acp
   * takes all the same and carries on past. `refused` where Althar is to refuse it. `prints` is what it then prints, a line at a
   * time, as Codex streams it on the command's own call; nothing unless said.
   */
  | { readonly run: string; readonly refused?: true; readonly prints?: string }
  /**
   * Leaves `bun dev` running in the background, as Claude Code reports a command it sends there, saying where it serves: stopping it ends it.
   * `quietly`, a real server whose output says nothing; `exits`, it fails by itself a moment later; `apart`, a real server
   * under a shell in a process group of its own, of which stopping it ends the shell alone;
   * `kept`, one with no output file, which the agent says it didn't stop; `apart-kept`, one apart, which it says so of too.
   */
  | { readonly serve: true | 'quietly' | 'exits' | 'apart' | 'kept' | 'apart-kept' }
  /** Writes a line in this file of its folder and commits it in the repository it is in, as a lead commits as it goes. */
  | { readonly commit: string; readonly message?: string }
  /** Leaves a line in this file of its folder and doesn't commit it. */
  | { readonly leaves: string }
  /** Deletes this file of its folder. */
  | { readonly deletes: string }
  /** Merges this ref into its branch, keeping both sides of each conflict, and commits the merge, as a lead brings it up to date. */
  | { readonly merge: string }
  /**
   * Waits for words steered into its turn (`FakeAgentOptions.steers`), as the person sends them now while it works:
   * `takes` them and goes on, kept with what it was given as steered; `refuses` them as an adapter does whose turn ended
   * as they came (`promptRequired`), and goes on. Stopped as it waits, its turn ends so.
   */
  | { readonly steered: 'takes' | 'refuses' }
  /** Asks the person a plain question, as an MCP server's form does, and repeats the answer. Stopped as it waits, its turn ends so. */
  | { readonly question: true }
  /** Says it waits for the network, as Codex does offline, its turn never ending: over once it is stopped. */
  | { readonly reconnects: true }
  /** Ends its turn at once as an agent that never reached its model does, with nothing done and no tokens used. */
  | { readonly blank: true }
  /** Ends the turn so; a turn with no end ends as done. */
  | { readonly end: 'cancelled' | 'refusal' | 'max_tokens' }
  /**
   * Fails the turn: its account signed out, out of usage (Claude Code's message, no reset said), its session lost (as
   * claude-agent-acp says a session whose process died), its service failing (Anthropic's API, as Claude Code gives up),
   * or its agent going on its own, as one that crashes does.
   */
  | { readonly fail: 'signed-out' | 'usage-limit' | 'lost' | 'service' | 'gone' }

/** A turn: what the agent does in it, in order. */
export type Turn = ReadonlyArray<Act>

/**
 * Who a session is, by the tools Althar offers it, never by its brief: a lead has finish_step (or draft_review, leading
 * a review from outside), a reviewer report_review, the coordinator draft_task, and a lead's helper none of those.
 */
export type Role = 'coordinator' | 'lead' | 'reviewer' | 'helper'

export const ROLES: ReadonlyArray<Role> = ['coordinator', 'lead', 'reviewer', 'helper']

/**
 * Each role's turns to come, in order, which a test adds to as it goes; what each scripted turn was given and what
 * Althar answered each call, in order; and what went otherwise than written.
 */
export type Script = { readonly [R in Role]: Array<Turn> } & {
  /** What each scripted turn was given: its prompt, and the words steered into it after (`steered`). */
  readonly given: Array<{ readonly role: Role; readonly prompt: string; readonly steered?: true }>
  readonly answered: Array<Answered>
  /** A call refused, or not, unlike its act says; a prompt to a role after its last scripted turn, played from its markers. */
  readonly wrong: Array<string>
}

/** A script as the fake agent plays it: the turns it takes, and where it tells what it was given and answered. */
export interface Playing {
  /** The role's next turn, for a prompt it was given; none where it has none left, or never had one. */
  readonly take: (role: Role, prompt: string) => Turn | undefined | Promise<Turn | undefined>
  readonly given: { push(given: Script['given'][number]): unknown }
  readonly answered: { push(answered: Answered): unknown }
  readonly wrong: { push(wrong: string): unknown }
  /** Told as an agent begins to wait for words in its turn (`steered`), all it said before heard by Althar, and as it is over. */
  readonly waits?: (waiting: boolean) => Promise<void>
  /** Over once all it told is kept: what a turn told is there before Althar hears the turn end. */
  readonly kept?: () => Promise<void>
}

/** A script of this process's, as the fake plays it. */
export const playing = (script: Script): Playing => ({
  take: (role, prompt) => {
    const turn = script[role].shift()
    if (turn === undefined && script.given.some((one) => one.role === role))
      script.wrong.push(`The ${role} was prompted after its last scripted turn: ${prompt.slice(0, 200)}`)
    return turn
  },
  given: script.given,
  answered: script.answered,
  wrong: script.wrong,
})

/** A script with these turns, and none for the roles it doesn't name. */
export const script = (turns: { readonly [R in Role]?: ReadonlyArray<Turn> } = {}): Script => ({
  coordinator: [...(turns.coordinator ?? [])],
  lead: [...(turns.lead ?? [])],
  reviewer: [...(turns.reviewer ?? [])],
  helper: [...(turns.helper ?? [])],
  given: [],
  answered: [],
  wrong: [],
})

/** Throws, saying what, unless every turn was played, each as written, and no role was prompted past its last. */
export const played = (script: Script): void => {
  const left = ROLES.flatMap((role) => (script[role].length === 0 ? [] : [`${script[role].length} of the ${role}'s turns weren't played`]))
  const wrong = [...script.wrong, ...left]
  if (wrong.length > 0) throw new Error(`The script didn't play as written:\n- ${wrong.join('\n- ')}`)
}

/** The role of a session offered these tools. */
export const roleOf = (offered: ReadonlySet<string>): Role =>
  offered.has('finish_step') || offered.has('draft_review')
    ? 'lead'
    : offered.has('report_review')
      ? 'reviewer'
      : offered.has('draft_task')
        ? 'coordinator'
        : 'helper'
