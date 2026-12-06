import type { Agent } from '../../workspace/elsewhere/conversations'

/*
 * The tools whose conversations Althar brings in (workflow/tasks/elsewhere.ts, docs/decisions/workspaces-and-runs.md, "Bringing in
 * other tools' work"), each as it runs and keeps them, so the parts that read one ask it rather than its name.
 */

/** A tool whose conversations Althar brings in. */
export interface BroughtTool {
  readonly tool: Agent
  /** The agent of Althar's whose words a conversation of it carries, as a brief names who said them. */
  readonly agentId: string
  /** The names its program goes by, and where its script sits in a package, as a process runs it (open.ts). */
  readonly programs: ReadonlyArray<string>
  readonly script: string
  /**
   * How a conversation of it is told open in another process (open.ts): by its records of the processes that have one
   * open (Claude Code's), or by the lock a process holds on it (Codex's).
   */
  readonly open: 'records' | 'lock'
}

export const BROUGHT_TOOLS: ReadonlyArray<BroughtTool> = [
  { tool: 'claude_code', agentId: 'claude-code', programs: ['claude'], script: '/@anthropic-ai/claude-code/', open: 'records' },
  { tool: 'codex', agentId: 'codex', programs: ['codex'], script: '/@openai/codex/', open: 'lock' },
]

/** The tool a conversation brought in names, as its item or its key keeps it; undefined for any other. */
export const broughtTool = (tool: unknown): BroughtTool | undefined => BROUGHT_TOOLS.find((one) => one.tool === tool)
