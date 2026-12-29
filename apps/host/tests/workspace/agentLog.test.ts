import { describe, expect, it } from 'vitest'

import { journalStderr } from '../../src/workspace/agentLog'

/*
 * What agents say on stderr reaches the workspace's journal a line at a time,
 * tagged with the agent and its pid, as the desktop keeps it in agents.log:
 * an MCP server that wouldn't start says why where the person can read it.
 * A token in it never does; a chatty agent can't use up the journal's room
 * for the workspace's own warnings; and each write is whole lines a pipe takes whole.
 */

const lines = () => {
  const written: Array<Record<string, unknown>> = []
  const writes: Array<string> = []
  let at = 0
  const due: Array<() => void> = []
  const stderr = journalStderr({
    write: async (text) => {
      writes.push(text)
      expect(text.endsWith('\n')).toBe(true)
      for (const line of text.slice(0, -1).split('\n')) written.push(JSON.parse(line) as Record<string, unknown>)
    },
    now: () => at,
    later: (_after, then) => void due.push(then),
  })
  /** The clock moved on, and what was due by then run, unless `held`, as a timer late to fire is. */
  const pass = (ms: number, held = false) => {
    at += ms
    if (!held) for (const then of due.splice(0)) then()
  }
  /** What was due, run late. */
  const late = () => {
    for (const then of due.splice(0)) then()
  }
  return { written, writes, stderr, pass, late }
}

describe('what agents say on a workspace’s stderr', () => {
  it('is written a line at a time, each with its agent and pid, however it arrives', async () => {
    const { written, stderr } = lines()
    stderr('claude-code', 'MCP server "linear" failed to st', 41)
    stderr('codex', 'warning: one\n', 42)
    stderr('claude-code', 'art: spawn npx ENOENT\r\n\n', 41)
    await stderr.flushed()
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

  it('writes a very long line in pieces a write takes whole, the oldest held line once too many processes hold one, and a process’s last words as it ends', async () => {
    const { written, writes, stderr } = lines()
    stderr('claude-code', 'x'.repeat(8 * 1024 + 5), 1)
    await stderr.flushed()
    // Too long to hold, it goes as it stands: all of it, in pieces.
    expect(written.map((line) => String(line['stderr']).length).reduce((sum, length) => sum + length, 0)).toBe(8 * 1024 + 5)
    for (const text of writes) expect(Buffer.byteLength(text)).toBeLessThanOrEqual(4096)
    stderr('claude-code', 'held', 1)
    for (let pid = 2; pid <= 65; pid++) stderr('codex', `half ${pid}`, pid)
    await stderr.flushed()
    // The 65th held line pushes out the first held: pid 1's.
    expect(written.at(-1)).toMatchObject({ pid: 1, stderr: 'held' })
    // Its stderr over, a process's last words go at once, newline or not.
    stderr('codex', '', 65, true)
    await stderr.flushed()
    expect(written.at(-1)).toMatchObject({ pid: 65, stderr: 'half 65' })
  })

  it('takes out what looks like a credential before it is written', async () => {
    const { written, stderr } = lines()
    stderr('claude-code', 'calling https://me:hunter2@api.example/x with Authorization: Bearer sk-abcdefghijklmnop\n', 7)
    stderr('codex', 'GITHUB_TOKEN=ghp_abcdefghijklmnopqrst failed\n', 8)
    await stderr.flushed()
    const text = JSON.stringify(written)
    for (const secret of ['hunter2', 'sk-abcdefghijklmnop', 'ghp_abcdefghijklmnopqrst']) expect(text).not.toContain(secret)
    expect(text).toContain('[REDACTED]')
  })

  it('takes out a credential whole where a long line’s pieces would have cut it in two', async () => {
    const { written, stderr } = lines()
    // Its token runs over where a line too long to hold is cut, 8 KiB in.
    stderr('codex', `${'x'.repeat(8 * 1024 - 8)} ghp_abcdefghijklmnopqrstuvwxyz`, 3)
    stderr('codex', ' and on\n', 3)
    await stderr.flushed()
    const text = written.map((line) => String(line['stderr'])).join('')
    expect(text).not.toContain('ghp_')
    expect(text).not.toContain('qrstuvwxyz')
  })

  it('drops what a chatty agent says past its share of the journal’s window, and says how many once it is over', async () => {
    const { written, stderr, pass } = lines()
    stderr('codex', 'line\n'.repeat(200), 9)
    stderr('claude-code', 'still heard\n', 10)
    await stderr.flushed()
    expect(written.filter((line) => line['agent'] === 'codex')).toHaveLength(150)
    expect(written.filter((line) => line['agent'] === 'claude-code')).toHaveLength(1)
    // Agents together are held to fewer lines than the journal keeps of the unit in its window, the workspace's own warnings too.
    for (let agent = 0; agent < 5; agent++) stderr(`agent-${agent}`, 'busy\n'.repeat(150), 100 + agent)
    await stderr.flushed()
    expect(written.filter((line) => line['message'] === 'agent stderr')).toHaveLength(400)
    pass(30_000)
    await stderr.flushed()
    expect(written.filter((line) => line['message'] === 'agent stderr dropped')).toContainEqual({
      level: 'WARN',
      message: 'agent stderr dropped',
      agent: 'codex',
      dropped: 50,
    })
    // A new window: it is heard again.
    stderr('codex', 'heard again\n', 9)
    await stderr.flushed()
    expect(written.at(-1)).toMatchObject({ agent: 'codex', stderr: 'heard again' })
  })

  it('ends each window once, though its timer fires after a line has begun the next', async () => {
    const { written, stderr, pass, late } = lines()
    stderr('codex', 'line\n'.repeat(151), 9)
    // The window over, its timer not yet run: the next line ends it, and begins the next.
    pass(30_000, true)
    stderr('codex', 'line\n'.repeat(100), 9)
    // The timer, late, ends nothing more: the next window's count stands.
    late()
    stderr('codex', 'line\n'.repeat(100), 9)
    await stderr.flushed()
    const heard = written.filter((line) => line['message'] === 'agent stderr')
    expect(heard).toHaveLength(150 + 150)
    expect(written.filter((line) => line['message'] === 'agent stderr dropped')).toHaveLength(1)
  })
})
