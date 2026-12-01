import { describe, expect, it } from 'vitest'

import { journalStderr } from '../src/agentLog'

/*
 * What agents say on stderr reaches the home's journal a line at a time,
 * tagged with the agent and its pid, as the desktop keeps it in agents.log:
 * an MCP server that wouldn't start says why where the person can read it.
 */

const lines = () => {
  const written: Array<Record<string, unknown>> = []
  const stderr = journalStderr((line) => {
    expect(line.endsWith('\n')).toBe(true)
    written.push(JSON.parse(line) as Record<string, unknown>)
  })
  return { written, stderr }
}

describe('what agents say on a home’s stderr', () => {
  it('is written a line at a time, each with its agent and pid, however it arrives', () => {
    const { written, stderr } = lines()
    stderr('claude-code', 'MCP server "linear" failed to st', 41)
    stderr('codex', 'warning: one\n', 42)
    stderr('claude-code', 'art: spawn npx ENOENT\r\n\n', 41)
    expect(written).toEqual([
      { level: 'INFO', message: 'agent stderr', agent: 'codex', pid: 42, stderr: 'warning: one' },
      {
        level: 'INFO',
        message: 'agent stderr',
        agent: 'claude-code',
        pid: 41,
        stderr: 'MCP server "linear" failed to start: spawn npx ENOENT',
      },
    ])
  })

  it('writes a very long line in pieces, and the oldest held line once too many processes hold one', () => {
    const { written, stderr } = lines()
    stderr('claude-code', 'x'.repeat(8 * 1024 + 5), 1)
    expect(written.map((line) => String(line['stderr']).length)).toEqual([8 * 1024])
    for (let pid = 2; pid <= 65; pid++) stderr('codex', `half ${pid}`, pid)
    // The 65th held line pushes out the first held: pid 1's rest.
    expect(written.at(-1)).toMatchObject({ pid: 1, stderr: 'xxxxx' })
  })
})
