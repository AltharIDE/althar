/*
 * What a test tells the fake agent to do, turn by turn, so it never reads
 * what Althar wrote to know. A test gives each role the turns its sessions
 * take (`FakeAgentOptions.script`), and each prompt a session of that role is
 * given plays the next, whatever it says: the acts in order, then the turn's
 * end. Where a role has none left, the fake plays as its markers say. What
 * each call was answered is kept for the test (`answered`), which asserts
 * Althar's words itself where they are what it tests.
 */

/** What one of Althar's tools is called with. */
export type ToolInput = Readonly<Record<string, unknown>>

/** What a turn may go by, besides what the test said: where its session works. Never the words it was sent. */
export interface Seen {
  readonly cwd: string
}

/** What one of Althar's tools answered a scripted call, in its words, and whether it refused it. */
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
  /** Uses a tool of its own, titled so, as it reads a file: a step in the thread, which parts what it says around it. */
  | { readonly uses: string }
  /** Calls one of Althar's tools with this input, or with what a function makes of where it works (a commit's hash). */
  | { readonly call: string; readonly input?: ToolInput | ((seen: Seen) => ToolInput | Promise<ToolInput>) }
  /** Writes a line in this file of its folder and commits it, as a lead commits as it goes. */
  | { readonly commit: string; readonly message?: string }
  /** Does this in its folder, as it writes or deletes a file it doesn't commit. */
  | { readonly does: (seen: Seen) => void | Promise<void> }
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

/** Each role's turns to come, in order, which a test adds to as it goes; and what each call was answered, in order. */
export type Script = { readonly [R in Role]: Array<Turn> } & { readonly answered: Array<Answered> }

/** A script with these turns, and none for the roles it doesn't name. */
export const script = (turns: { readonly [R in Role]?: ReadonlyArray<Turn> } = {}): Script => ({
  coordinator: [...(turns.coordinator ?? [])],
  lead: [...(turns.lead ?? [])],
  reviewer: [...(turns.reviewer ?? [])],
  helper: [...(turns.helper ?? [])],
  answered: [],
})

/** The role of a session offered these tools. */
export const roleOf = (offered: ReadonlySet<string>): Role =>
  offered.has('finish_step') || offered.has('draft_review')
    ? 'lead'
    : offered.has('report_review')
      ? 'reviewer'
      : offered.has('draft_task')
        ? 'coordinator'
        : 'helper'
