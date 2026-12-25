import { write as writeFd } from 'node:fs'

import { type AgentStderr, redact } from '@althar/runtime'

/*
 * What each agent's process writes to stderr, in the workspace's journal, as the
 * desktop keeps it in agents.log: an MCP server that wouldn't start, a
 * sign-in that lapsed, an agent's own crash. Without it a workspace kept only the
 * last few kilobytes, for the error when an agent stopped, and a server that
 * failed in a task said nothing anywhere the person could read. One JSON line
 * per line the agent wrote, as the workspace logs its own, tagged with the agent
 * and its pid: `journalctl --user -u althar-host` shows them.
 *
 * What looks like a credential is taken out first, as from a failed
 * command's output (`redact`): a token a server prints stays out of the
 * journal. The journal keeps at most so many lines of the unit in its window
 * (service/service.ts: LogRateLimitBurst in LogRateLimitIntervalSec), and drops the
 * rest, the workspace's own warnings too; so agents together write at most LINES
 * in that window, and each of them AGENT_LINES, and past that what one says
 * is dropped, a line saying how many once the window is over. Lines go out a
 * tick's worth at a time, written off the runtime's thread, each write whole
 * lines no longer than a pipe writes whole, so none breaks into the workspace's
 * own. A process's last words without a newline go as its stderr ends.
 */

/** The most agents' processes whose half-written line is held at once; the oldest is written out to make room. */
const HELD = 64

/**
 * A line longer than this is written as it stands, in pieces, so one process can't hold the journal's line: redacted as
 * one, so no piece's end cuts what `redact` would take out in two.
 */
const LONGEST = 8 * 1024

/** The journal's window for the unit (service/service.ts), and how many lines agents together, and each, may write in it. */
const WINDOW = 30_000
const LINES = 400
const AGENT_LINES = 150

/** The most bytes one write takes: what a pipe writes whole, so a line never breaks into the workspace's own. */
const WHOLE = 4096

export interface JournalOptions {
  /** Writes whole lines to the journal; the default writes them to stderr, off the runtime's thread. */
  readonly write?: (text: string) => Promise<void>
  /** The time now, in milliseconds. */
  readonly now?: () => number
  /** Runs `then` once `after` milliseconds have gone, for the line that says what was dropped. */
  readonly later?: (after: number, then: () => void) => void
}

/** Writes to stderr through the thread pool, all of it: the runtime's thread never waits for the journal. */
const toStderr = (text: string) =>
  new Promise<void>((resolve) => {
    const bytes = Buffer.from(text)
    const from = (at: number) =>
      writeFd(2, bytes, at, bytes.length - at, null, (error, written) => {
        if (error === null && at + written < bytes.length) return from(at + written)
        resolve()
      })
    from(0)
  })

/** One line as the journal keeps it, in pieces where it would be longer than one whole write. */
const linesOf = (fields: Record<string, unknown>, text: string): ReadonlyArray<string> => {
  const line = `${JSON.stringify({ ...fields, stderr: text })}\n`
  if (Buffer.byteLength(line) <= WHOLE || text.length <= 1) return [line]
  const half = Math.ceil(text.length / 2)
  return [...linesOf(fields, text.slice(0, half)), ...linesOf(fields, text.slice(half))]
}

export const journalStderr = (options: JournalOptions = {}): AgentStderr & { readonly flushed: () => Promise<void> } => {
  const write = options.write ?? toStderr
  const now = options.now ?? Date.now
  const later =
    options.later ??
    ((after, then) => {
      setTimeout(then, after).unref()
    })
  const held = new Map<number, { readonly agent: string; text: string }>()

  // This window's lines, of all agents and of each, and what each had dropped; and which window it is (`round`), so the
  // line that says what was dropped ends only the window it was due for.
  let started = -Infinity
  let round = 0
  let all = 0
  const each = new Map<string, { lines: number; dropped: number }>()
  let telling = false

  // What waits to be written, and the writes under way, one after another.
  let queued: Array<string> = []
  let writing = Promise.resolve()
  let flushing = false
  const flush = () => {
    flushing = false
    const lines = queued
    queued = []
    let batch = ''
    const batches: Array<string> = []
    for (const line of lines) {
      if (batch !== '' && Buffer.byteLength(batch) + Buffer.byteLength(line) > WHOLE) {
        batches.push(batch)
        batch = ''
      }
      batch += line
    }
    if (batch !== '') batches.push(batch)
    for (const text of batches) writing = writing.then(() => write(text)).catch(() => undefined)
  }
  const queue = (lines: ReadonlyArray<string>) => {
    queued.push(...lines)
    if (flushing) return
    flushing = true
    setImmediate(flush)
  }

  /** The window over: a line for each agent that had some dropped, and a fresh count. */
  const roll = () => {
    telling = false
    for (const [agent, counted] of each)
      if (counted.dropped > 0)
        queue([`${JSON.stringify({ level: 'WARN', message: 'agent stderr dropped', agent, dropped: counted.dropped })}\n`])
    each.clear()
    all = 0
    started = now()
    round++
  }

  const out = (agent: string, pid: number, text: string) => {
    if (text.trim() === '') return
    if (now() - started >= WINDOW) roll()
    const counted = each.get(agent) ?? { lines: 0, dropped: 0 }
    each.set(agent, counted)
    if (all >= LINES || counted.lines >= AGENT_LINES) {
      counted.dropped++
      if (!telling) {
        telling = true
        // Over already by then, as a line after the window's end rolls it, the window is never ended twice.
        const due = round
        later(Math.max(0, started + WINDOW - now()), () => {
          if (round === due) roll()
        })
      }
      return
    }
    const lines = linesOf({ level: 'INFO', message: 'agent stderr', agent, pid }, redact(text))
    all += lines.length
    counted.lines += lines.length
    queue(lines)
  }

  const stderr: AgentStderr = (agent, chunk, pid, ended) => {
    const was = held.get(pid)
    let text = (was?.text ?? '') + chunk
    let end = text.indexOf('\n')
    while (end >= 0) {
      out(agent, pid, text.slice(0, end).replace(/\r$/, ''))
      text = text.slice(end + 1)
      end = text.indexOf('\n')
    }
    held.delete(pid)
    // Its stderr over, its last words go now, newline or not; and a line too long to hold goes as it stands.
    if (ended === true || text.length > LONGEST) return out(agent, pid, text)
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
  return Object.assign(stderr, {
    /** Once what was said so far is written. */
    flushed: async () => {
      if (flushing) flush()
      await writing
    },
  })
}
