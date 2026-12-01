import type { AgentStderr } from '@althar/runtime'

/*
 * What each agent's process writes to stderr, in the home's journal, as the
 * desktop keeps it in agents.log: an MCP server that wouldn't start, a
 * sign-in that lapsed, an agent's own crash. Without it a home kept only the
 * last few kilobytes, for the error when an agent stopped, and a server that
 * failed in a task said nothing anywhere the person could read. One JSON line
 * per line the agent wrote, as the home logs its own, tagged with the agent
 * and its pid: `journalctl --user -u althar-host` shows them.
 */

/** The most agents' processes whose half-written line is held at once; the oldest is written out to make room. */
const HELD = 64

/** A line longer than this is written in pieces, so one process can't hold the journal's line. */
const LONGEST = 8 * 1024

export const journalStderr = (write: (line: string) => void = (line) => void process.stderr.write(line)): AgentStderr => {
  const held = new Map<number, { readonly agent: string; text: string }>()
  const out = (agent: string, pid: number, text: string) => {
    if (text.trim() !== '') write(`${JSON.stringify({ level: 'INFO', message: 'agent stderr', agent, pid, stderr: text })}\n`)
  }
  return (agent, chunk, pid) => {
    const was = held.get(pid)
    let text = (was?.text ?? '') + chunk
    let end = text.indexOf('\n')
    while (end >= 0) {
      out(agent, pid, text.slice(0, end).replace(/\r$/, ''))
      text = text.slice(end + 1)
      end = text.indexOf('\n')
    }
    while (text.length > LONGEST) {
      out(agent, pid, text.slice(0, LONGEST))
      text = text.slice(LONGEST)
    }
    held.delete(pid)
    if (text === '') return
    held.set(pid, { agent, text })
    if (held.size > HELD) {
      const [oldest] = held
      if (oldest !== undefined) {
        out(oldest[1].agent, oldest[0], oldest[1].text)
        held.delete(oldest[0])
      }
    }
  }
}
