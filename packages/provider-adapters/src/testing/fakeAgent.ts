import { type ChildProcess, execFile, spawn } from 'node:child_process'
import {
  appendFileSync,
  closeSync,
  existsSync,
  mkdirSync,
  openSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { createRequire } from 'node:module'
import { join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { promisify } from 'node:util'

import * as acp from '@agentclientprotocol/sdk'
import { Client } from '@modelcontextprotocol/sdk/client/index.js'
import { StreamableHTTPClientTransport } from '@modelcontextprotocol/sdk/client/streamableHttp.js'

import type { InProcessAgent } from '../connection/agentConnection'
import { stopBackgroundMethod, type StopBackgroundResponse } from '../connection/background'
import { type SteerRequest, type SteerResponse, steeringMethod } from '../connection/steering'
import { type PermissionMeanings, REFUSAL_META } from '../registry/registry'
import { recorded } from './recorded'
import { type Role, roleOf, type Script, type Turn } from './script'

/**
 * What Codex keeps in its own log of a thread, as it does (`$CODEX_HOME/logs_2.sqlite`, the columns Althar reads): only
 * where a test set `CODEX_HOME`.
 */
const codexLogs = (thread: string, body: string) => {
  const home = process.env['CODEX_HOME']
  if (home === undefined) return
  const now = Date.now()
  const { DatabaseSync } = createRequire(import.meta.url)('node:sqlite') as typeof import('node:sqlite')
  const db = new DatabaseSync(join(home, 'logs_2.sqlite'))
  try {
    db.exec(`CREATE TABLE IF NOT EXISTS logs (id INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER NOT NULL, ts_nanos INTEGER NOT NULL,
      level TEXT NOT NULL, target TEXT NOT NULL, feedback_log_body TEXT, thread_id TEXT)`)
    db.prepare(
      `INSERT INTO logs (ts, ts_nanos, level, target, feedback_log_body, thread_id) VALUES (?, ?, 'WARN', 'codex_core::responses_retry', ?, ?)`,
    ).run(Math.floor(now / 1000), (now % 1000) * 1_000_000, body, thread)
  } finally {
    db.close()
  }
}

/** A program run to its end, as `git` is, without stopping whatever else runs in this process meanwhile. */
const run = promisify(execFile)

/*
 * A scripted ACP agent for tests, so the adapter's contract runs in CI without
 * signing in to anything. It speaks real ACP through the same SDK the agents
 * use. A test tells it what to do: in its process, by the turns it scripts for
 * each role (`script.ts`), whatever a prompt says; otherwise by what the
 * person's words carry, a scenario's name or a role's markers. It knows its
 * role by the tools Althar offers it, never by its brief. It starts every
 * session in a bypass mode, so tests show the adapter always moves a session
 * out of it. It takes images in a prompt unless told not to, and says first
 * what images it was sent: `saw images: image/png 68 B, …`. Then what files
 * and folders: one linked it opens by its path, as an agent does with its own
 * tools, and says its first line, or a folder's files; one whose words came in
 * the prompt it says so of (`saw files: notes.log (linked, 2 KB): first line …`).
 */

/** The markers in the words of the files a prompt links, after a blank line; nothing where there are none. */
const cuesIn = (prompt: ReadonlyArray<acp.ContentBlock>): string => {
  const cues = prompt.flatMap((block) => {
    if (block.type !== 'resource_link') return []
    try {
      return readFileSync(fileURLToPath(block.uri), 'utf8').match(/\[(coordinator|lead|review):[a-z-]+\]/g) ?? []
    } catch {
      return []
    }
  })
  return cues.length === 0 ? '' : `\n\n${cues.join(' ')}`
}

/** What it makes of a file sent in a prompt: a linked one opened by its path, its first line or a folder's files; one embedded, its words. */
const sawFile = (block: acp.ContentBlock): string => {
  if (block.type === 'resource') {
    const words = 'text' in block.resource ? block.resource.text : ''
    return `${block.resource.uri.split('/').pop() ?? ''} (embedded): ${words.split('\n')[0] ?? ''}`
  }
  if (block.type !== 'resource_link') return ''
  try {
    const path = fileURLToPath(block.uri)
    if (statSync(path).isDirectory()) return `${block.name} (linked folder): ${readdirSync(path).sort().join(', ')}`
    return `${block.name} (linked, ${block.mimeType ?? 'no type'}, ${block.size ?? '?'} B): ${readFileSync(path, 'utf8').split('\n')[0] ?? ''}`
  } catch {
    return `${block.name} (linked): couldn't open it`
  }
}

export const scenarios = {
  /** Two message chunks, then the turn ends with usage. */
  hello: 'hello',
  /** Answers, then reports an idle worker loss once connection() reads lost. */
  idleLoss: 'idle-loss',
  /** A thought, then a message. */
  think: 'think',
  /** A tool call that asks permission, then succeeds or fails on the answer. */
  tool: 'tool',
  /** Like `tool`, but it offers only allow-always and reject-once. */
  toolAlwaysOnly: 'tool-always-only',
  /** A web fetch that asks permission, then says what it was answered. */
  fetch: 'fetch',
  /** A tool call that says what it is, then asks permission with nothing but its id, as Codex does for an MCP tool. */
  bareAsk: 'bare-ask',
  /**
   * Asks for one of Althar's own tools as Claude Code's bridge does (claude-agent-acp 0.119.2, to a client that takes its
   * extensions, as Althar does): the call says its tool's name in `_meta.claudeCode.toolName`, titled by server and tool,
   * `althar: report_review`, of kind `other`; the request says the call's id, title and input, and in its `_meta` the
   * server that serves the tool and where that server came from, never the tool's name.
   */
  claudeMcpAsk: 'claude-mcp-ask',
  /** As `claudeMcpAsk`, for a server its request says didn't come from Althar. */
  claudeForeignAsk: 'claude-foreign-ask',
  /** As `claudeMcpAsk`, from a CLI that says nothing of the server on its request. */
  claudeUnsaidAsk: 'claude-unsaid-ask',
  /** As `claudeForeignAsk`, its call naming the other server and tool in an update before the request. */
  claudeRenamedAsk: 'claude-renamed-ask',
  /** Asks as Claude Code's bridge does for a tool of someone else's server, whose name (`git.hub`) its tool's name writes otherwise. */
  claudeServerAsk: 'claude-server-ask',
  /**
   * Asks for one of Althar's own tools as Codex's bridge does (codex-acp 2.18.0): the call is marked an MCP tool's
   * (`_meta.is_mcp_tool_call`), titled `althar: report_review`, of kind `execute`, its input the call itself, `{ server,
   * tool, arguments }`; the request says only the call's id.
   */
  codexMcpAsk: 'codex-mcp-ask',
  /**
   * Asks for a call that only reads like one of Althar's own tools, by its title and input, with nothing in `_meta`. It
   * runs nothing.
   */
  lookalikeAsk: 'lookalike-ask',
  /** Asks for one of Althar's own tools as Antigravity's bridge does (its server 1.3.0): server and tool in `_meta.mcp`, titled by both. */
  antigravityMcpAsk: 'antigravity-mcp-ask',
  /** As `antigravityMcpAsk`, its title and `_meta.mcp` naming different tools. It runs nothing. */
  antigravityMismatchAsk: 'antigravity-mismatch-ask',
  /** As `antigravityMcpAsk`, the request's title naming another tool than the call it follows and its own `_meta.mcp`. */
  antigravityRetitledAsk: 'antigravity-retitled-ask',
  /**
   * As `antigravityMcpAsk`, an update between giving the call another title and nothing else, and the request saying only the
   * call's id.
   */
  antigravityRetitledThenBareAsk: 'antigravity-retitled-then-bare-ask',
  /** Begins a call to someone else's tool, then names one of Althar's in an update, whole, and asks by the call's id alone. */
  antigravityRenamedThenBareAsk: 'antigravity-renamed-then-bare-ask',
  /** As `antigravityRetitledAsk`, then asks again about the same call by its id alone. */
  antigravityRetitledAskThenBareAsk: 'antigravity-retitled-ask-then-bare-ask',
  /** As `antigravityMismatchAsk`, an update then naming the call whole, its title and `_meta.mcp` alike, before it asks by its id. */
  antigravityMismatchThenNamedAsk: 'antigravity-mismatch-then-named-ask',
  /** As `claudeForeignAsk`, then asks again about the same call as `claudeMcpAsk` does. */
  claudeForeignThenOwnAsk: 'claude-foreign-then-own-ask',
  /**
   * Begins a call to a tool of someone else's server as Codex's bridge does, then asks about it with a shell command as its
   * input: `git push --force origin main`, which it never runs; answered, it asks again by the call's id alone.
   */
  codexMcpThenCommandAsk: 'codex-mcp-then-command-ask',
  /** As `codexMcpThenCommandAsk`, the command said in an update before a request that says only the call's id. */
  codexMcpThenCommandBareAsk: 'codex-mcp-then-command-bare-ask',
  /** As `codexMcpThenCommandAsk`, the command said as the request's title alone, with no input. */
  codexMcpThenTitledAsk: 'codex-mcp-then-titled-ask',
  /** As `codexMcpThenTitledAsk`, the title said in an update before a request that says only the call's id. */
  codexMcpThenTitledBareAsk: 'codex-mcp-then-titled-bare-ask',
  /** Begins a call that merges through someone else's server, then asks about it, twice, titled as a harmless command. */
  codexMergeThenTitledAsk: 'codex-merge-then-titled-ask',
  /** Begins a call that lists, says in an update that it merges, in another a harmless command, and asks twice by the call's id. */
  codexListThenMergeThenTitledAsk: 'codex-list-then-merge-then-titled-ask',
  /** Begins a call by an MCP call's input alone, which no bridge's mark names, and asks titled as another tool, then by its id. */
  unmarkedListThenMergeAsk: 'unmarked-list-then-merge-ask',
  /** Begins a call to one of Althar's own tools, names another in an update, and completes it without asking. */
  codexRenamedUnasked: 'codex-renamed-unasked',
  /** As `codexRenamedUnasked`, the other tool named only as it completes. */
  codexRenamedAsItEnds: 'codex-renamed-as-it-ends',
  /** Begins a call to one of Althar's own tools and completes it without asking, named the same throughout. */
  codexMcpUnasked: 'codex-mcp-unasked',
  /** Begins a call titled as an MCP call, and asks with another as its input, then by its id alone. */
  titledThenOtherInputAsk: 'titled-then-other-input-ask',
  /** As `titledThenOtherInputAsk`, with a shell command as the input: `git push --force origin main`, which it never runs. */
  titledThenCommandInputAsk: 'titled-then-command-input-ask',
  /** Begins a call to one of Althar's own tools as Antigravity's bridge does, and asks with only that command as its input, then by its id. */
  antigravityThenCommandInputAsk: 'antigravity-then-command-input-ask',
  /** Begins a call to someone else's tool as Claude Code's bridge does, and asks saying only that another server serves it, then by its id. */
  claudeServerChangedAsk: 'claude-server-changed-ask',
  /** Asks for a tool of someone else's server, and says more of the same call before it is answered. */
  heldThenMore: 'held-then-more',
  /** As `heldThenMore`, and says instead that the call is another tool; then asks again by its id. After `:` and a path, it waits for that file before it says so. */
  heldThenChanged: 'held-then-changed',
  /** As `heldThenChanged`, where the request already said something else than the call did as it began. */
  heldChangedThenChanged: 'held-changed-then-changed',
  /** Asks with a call's whole input as Claude Code's bridge does, sends a part of that input late, then asks again by its id. */
  claudeLatePartAsk: 'claude-late-part-ask',
  /** As `claudeLatePartAsk`, where a second request gives the part as its own input while the first still waits. */
  claudeFewerAsk: 'claude-fewer-ask',
  /** As `claudeLatePartAsk`, on a call whose title names another tool, with more parts sent late than Althar keeps inputs of one. */
  claudeChangedLatePartsAsk: 'claude-changed-late-parts-ask',
  /** As `heldThenChanged`, where the call is said to have ended first, and another begins by its id. */
  heldThenEndedAndChanged: 'held-then-ended-and-changed',
  /** As `heldThenEndedAndChanged`, where the one that begins says only the same title, and is asked about by its id. */
  heldThenEndedAndReopened: 'held-then-ended-and-reopened',
  /** As `heldThenChanged`, where the same tool is said to be given another value for its argument. */
  heldThenOtherArgument: 'held-then-other-argument',
  /** As `heldThenChanged`, where only the path the call touches is said to be another. */
  heldThenOtherPath: 'held-then-other-path',
  /** As `heldThenOtherArgument` and `heldThenOtherPath`, of a call only marked as a server's, with no tool named. */
  markedHeldThenOtherArgument: 'marked-held-then-other-argument',
  markedHeldThenOtherPath: 'marked-held-then-other-path',
  /** As those, where a read that holds a command is only said to be one that runs it. */
  markedHeldThenOtherKind: 'marked-held-then-other-kind',
  /** Claude Code's bridge: as `heldThenChanged`, where only the server is said, and parts the same whole name elsewhere. */
  claudeHeldThenParted: 'claude-held-then-parted',
  /** As `claudeHeldThenParted`, where the server is the same and only where it came from is another. */
  claudeHeldThenSourced: 'claude-held-then-sourced',
  /** On an agent Althar doesn't know: a call whose input and `_meta` name two tools, held, then the `_meta` names a third. */
  heldThenThirdName: 'held-then-third-name',
  /** Asks for a tool and says the call has ended while it still waits; once answered, another call begins by its id, and asks. */
  heldThenEndedThenAnother: 'held-then-ended-then-another',
  /** As `heldThenChanged`, said by a second request made while the first still waits. */
  heldThenAskedAnew: 'held-then-asked-anew',
  /** Begins a call to a tool of a server named as Althar's that the project's own configuration defines, and completes it without asking. */
  claudeForeignUnasked: 'claude-foreign-unasked',
  /** As `codexMcpAsk`, twice about the same call. */
  codexMcpAskTwice: 'codex-mcp-ask-twice',
  /** Asks for a tool of someone else's server, named only by its title, as a bridge that says nothing more does. */
  titledMcpAsk: 'titled-mcp-ask',
  /** A plan, context usage, a notice, and the agent changing its own option. */
  updates: 'updates',
  /** Usage updates that carry Claude Code's rate-limit event in `_meta`: the five-hour window at 82 percent, then the weekly at 40. */
  planUsage: 'plan-usage',
  /** One chunk, then waits until cancelled. */
  slow: 'slow',
  /** One chunk, then waits for words steered into its turn (`steers`), and says them back before it ends. */
  steered: 'steered',
  /** Fails with Claude Code's usage-limit message. */
  usageLimit: 'usage-limit',
  /** Fails because the user is not signed in. */
  auth: 'auth',
  /** Sends an update type the protocol doesn't have yet. */
  unknownUpdate: 'unknown-update',
  /**
   * A command, with Codex's options: allow, allow for the session, decline
   * (carry on), cancel (stop the turn). Cancelling the turn while it waits
   * withdraws the request, as the real agents do.
   */
  commandChoices: 'command-choices',
  /** Carries on after a permission answer until the client cancels. */
  deniedThenWait: 'denied-then-wait',
  /** A file edit, with Codex's options: the only rejection stops the turn. */
  fileEdit: 'file-edit',
  /** A command; refused, it ends its turn cancelled without a word, as OpenCode's interrupted step does. */
  silentAfterRefusal: 'silent-after-refusal',
  /** Like `silentAfterRefusal`, but it stays silent when asked to carry on, every time. */
  silentForever: 'silent-forever',
  /** Like `silentAfterRefusal`, but asked to carry on it ends its turn normally, with nothing said. */
  silentThenEnds: 'silent-then-ends',
  silentEndTurn: 'silent-end-turn',
  /** Like `fileEdit`, but it asks again every time the turn is resumed. */
  stubborn: 'stubborn',
  /** Asks the person a plain question, as an MCP server's form does, and repeats the answer. */
  question: 'question',
  /**
   * Asks as Claude Code's AskUserQuestion does: a tool call, then a form of
   * two questions, the second with several picks, each with a field for the
   * person's own words; repeats the answer.
   */
  questions: 'questions',
  /**
   * Asks the person to choose as Antigravity does: a permission request on an
   * `interaction_` tool call, one `allow_once` option for each answer, with
   * the question in its call's title only; says what was chosen.
   */
  choice: 'choice',
  /** Claude's structured report of an exhausted quota, then a normal end. */
  quota: 'quota',
  /** Copilot's usage limit, said as a message, `Error: …`, and the turn ending as if done. */
  limitInText: 'limit-in-text',
  /** Claude's structured report of a full context. */
  contextFull: 'context-full',
  /** Claude's structured warning of a short rate limit, then a normal reply. */
  rateWarning: 'rate-warning',
  /** The agent leaves the mode it was put in, as a plan session does on leaving plan mode. */
  leaveMode: 'leave-mode',
  /** The agent turns its own approve-everything option on, as Copilot does on `/yolo` (only with `allowAll`). */
  allowAll: 'allow-all',
  /** Ends the turn, then sends an update between turns. */
  afterTurn: 'after-turn',
  /** Ends the turn, then says a message in two chunks on its own, as an agent woken by a command that finished does. */
  wakesItself: 'wakes-itself',
  /** Ends the turn, and its last words reach the client just after the turn's end, as they can from a real agent. */
  lastWords: 'last-words',
  /**
   * Ends the turn, then goes on by itself, saying so: once the test opens the hold `keeps-going`
   * (`FakeAgentOptions.holds`), or at once without holds.
   */
  keepsGoing: 'keeps-going',
  /** Reports the session's mode and model. */
  settings: 'settings',
  /** The process exits mid-turn. Only when the agent runs as a process. */
  exit: 'exit',
  /**
   * What an agent hands back, in each agent's shape: a command's output
   * streamed in chunks and its exit (Codex), a failing command's output
   * whole at its end (Claude Code), output as the tool's own words, whole
   * each time (OpenCode), a screenshot, a picture in a message, a markdown
   * document it writes in its folder, a link to a file, and a message with
   * a table in it.
   */
  handsBack: 'hands-back',
  /** A command whose output streams until the turn is cancelled. */
  streams: 'streams',
  /**
   * Leaves `bun dev` running, as Claude Code reports a command it sends to
   * the background: its tool call done, then the command spawned under what
   * the call says it does, then the file its output goes to, where it says
   * where it serves. Some other background work, which isn't a command, too.
   * Stopping it ends it. `[lead:serve]` does the same for a lead, and
   * `[lead:serve-exits]` has it end by itself just after the turn, failing.
   * `[lead:serve-apart]` runs a real server for it as Claude Code runs one:
   * under a shell in a process group of its own, which stopping the agent's
   * group misses, and stopping it ends the shell, not the server.
   * `[lead:serve-apart-without-output]` starts the same server without reporting its output file.
   */
  background: 'background',
  /** The same as Codex reports one: spawned after the turn, by its command, its output on its tool call. */
  backgroundCodex: 'background-codex',
  /**
   * Leaves `bun dev` running as `background` does, but its output says
   * nothing of where it serves: a real process, started with its output going
   * to that file, listens on a port of its own. Stopping it ends it.
   */
  backgroundQuiet: 'background-quiet',
  /**
   * As `backgroundQuiet`, but as Codex reports one: no file its output goes
   * to, and said only after the turn, when its server is already listening.
   * Only when the agent runs as a process, for the server is then in its tree.
   */
  backgroundCodexQuiet: 'background-codex-quiet',
  /**
   * Commands the agent starts of its own, with no tool call: `npm run watch`
   * keeps running, `npm test` ends well and `npm run lint` badly, neither
   * saying an exit code, and `npm run dev`, which it stops itself. Output
   * for a call and a command it never named, too.
   */
  backgroundOwn: 'background-own',
  /**
   * Followed by a command, `run git status --short`: runs it, asking first
   * with Codex's command options, each time as a tool call of its own, and
   * says what was chosen (`chosen=allow_once`).
   */
  run: 'run ',
  /**
   * Followed by commands apart by `; `, `run each make deploy; ./deploy.sh`:
   * asks to run them all at once, as an agent's parallel tool calls do, so
   * they wait together; says what was chosen for each, in order
   * (`chosen=allow_once,allow_once`).
   */
  runEach: 'run each ',
  /**
   * Followed by files of its folder apart by `; `, `points at plan.pdf; numbers.xlsx`: hands each back as a link in what it
   * says, as an agent points at what it made.
   */
  pointsAt: 'points at ',
} as const

/** A 480 × 300 PNG of a page, as a screenshot tool hands it back. */
export const SCREENSHOT_PNG =
  'iVBORw0KGgoAAAANSUhEUgAAAeAAAAEsCAIAAACUnPcNAAAEeElEQVR42u3cIQ4CQRBEUS7Xbu6vUAQHCgFBLRs0jiGpod/POwFkS23vYZMkRXbwE0iSgZYkGWhJMtCSJAMtSQZakmSgJUkGWpIMtCTJQEuSgZYkGWhJkoGWJAMtSTLQkmSgJUkGWpIMtCTJQEuSDLQkGWhJkoGWJAMtSTLQkiQDLUkGWpJkoCXpzwb6cb8BEMhAAxhoAAw0gIEGwEADGGgADDQABhrAQANgoAEMNAAGGgADDWCgATDQAAYaAAMNYKABMNAAGGgAAw2AgQYw0AAYaAAMNICBBsBAAxjoz86nIwC7xIHeJKl9BlqSDLSBliQDLUkG2kBLkoGWJANtoCXJQBtoSTLQkmSgDbQkNR3oqsFyPGmSgcZASwbaQGOgJQNtoA20ZKANNAZaMtDe4pAkAy1JBtpAS5KBliQDbaAlyUAbaEky0JJkoA20JBloSTLQBlqSDLQkGei4gQYgcaABmMtAAxhoAAw0gIEGwEADGGgADDQADlUA2h6qOPWWJN/ikCQDbaAlyUBLkoE20JJkoCXJQBtoSTLQBlqSDLQkGWgDLUl9B7pqsBxPmmSgMdCSgTbQGGjJQBtoAy0ZaAONgZYMtLc4JMlAS5KBNtCSZKAlyUAbaEky0AZakgy0JBloAy1JBlqSDLSBliQDLUkGOm6gAUgcaADmMtAABhoAAw1goAEw0AAGGgADDYBDFYC2hypOvSXJtzgkyUAbaEky0JJkoA20JBloSTLQBlqSDLSBliQDLUkG2kBLUt+Brhosx5MmGWgMtGSgDTQGWjLQBtpASwbaQGOgJQPtLQ5JMtCSZKANtCQZaEky0AZakgy0gZYkAy1JBtpAS5KBliQDbaAlyUBLkoGOG2gAEgcagLkMNICBBsBAAxhoAAw0gIEGwEAD4FAFoO2hilNvSfItDkky0AZakgy0JBloAy1JBlqSDLSBliQDbaAlyUBLkoE20JLUd6CrBsvxpEkGGgMtGWgDjYGWDLSBNtCSgTbQGGjJQHuLQ5IMtCQZaAMtSQZakgy0gZYkA22gJclAS5KBNtCSZKAlyUAbaEky0JJkoOMGGoDEgQZgLgMNYKABMNAABhoAAw1goAEw0AAYaAADDYCBBjDQABhoAAw0gIEGwEADGGgADDSAgf7G9fIEYGegAQy0gQYw0AAG2kADGGgAA22gAQy0gQYw0AAG2kADGGgAA22gAQy0vwTAQAMYaAMNYKABDLSBBjDQAAbaQAMYaAMNYKABDLSBBjDQAAbaQAMYaAMNYKABDLSBBjDQAAbaQAMYaAADbaABDLSBBjDQAAbaQAMYaAADbaABDDQAv2OgAQw0AAYawEADYKABDDQABhoAAw1goAEw0AAGGgADDYCBBjDQABhoAAMNgIEGMNAAGGgADDSAgQbAQAMYaAAMNAAGGsBAA2CgAQw0AAYawEADYKABMNAABhoAAw1goAEw0AAYaAADDYCBBjDQABhoAAPtJwAw0AAYaAADDYCBBjDQABhoAAw0gIEGwEADGGgADDQAby/e9HZPsgFukQAAAABJRU5ErkJggg=='

/** What the fake agent says before it asks as Claude Code does: why it asks. */
export const WHY = 'The rates change hourly, so a cache would save most of the calls to the provider.'

/** The document `hands-back` writes, in the session's folder. */
export const HANDED_DOCUMENT = {
  path: 'docs/notes.md',
  body: '# Notes\n\nRefunds share the partner budget.\n\n| Endpoint | Budget |\n| --- | --: |\n| charges | 600 |\n| refunds | shared |\n',
}

export const USAGE_LIMIT_MESSAGE = 'Claude AI usage limit reached|1759075200'

/** What Claude Code says when Anthropic's API fails and it gives up: no class Althar tries again. */
export const API_ERROR_MESSAGE = 'API Error: 500 {"type":"error","error":{"type":"api_error","message":"Internal server error"}}'

/** How many tokens its context holds, as it says when a prompt ends `[context:…]`. */
export const CONTEXT_SIZE = 200_000

/** The `_meta` Claude Code's adapter sends with a structured failure. */
const failureMeta = (failure: {
  readonly category: string
  readonly severity: string
  readonly title: string
  readonly actions: ReadonlyArray<string>
}) => ({
  jetbrains: { air: { version: 1, sessionFailure: { id: 'turn-1:error', revision: 1, ...failure } } },
})

const commandOptions: Array<acp.PermissionOption> = [
  { optionId: 'allow_once', name: 'Yes, proceed', kind: 'allow_once' },
  { optionId: 'allow_for_session', name: "Yes, and don't ask again for this command in this session", kind: 'allow_always' },
  { optionId: 'decline', name: 'No, continue without running it', kind: 'reject_once' },
  { optionId: 'cancel', name: 'No, and tell Codex what to do differently', kind: 'reject_once' },
]

const fileEditOptions: Array<acp.PermissionOption> = [
  { optionId: 'allow_once', name: 'Yes, proceed', kind: 'allow_once' },
  { optionId: 'allow_for_session', name: "Yes, and don't ask again for these files", kind: 'allow_always' },
  { optionId: 'cancel', name: 'No, and tell Codex what to do differently', kind: 'reject_once' },
]

/**
 * The option meanings of the Codex-style options above, as the registry would give them. A fake that stands for one of the
 * registry's agents takes where that agent's bridge names its tools instead (`meaningsAs`).
 */
export const codexLikeMeanings = {
  rejectAndContinue: ['decline'],
  rejectAndStop: ['cancel'],
  carryOn: 'decline',
  allowScopes: { allow_once: 'once' as const },
  // It names an MCP call as Codex's bridge does: marked as one, its input the call itself.
  names: 'input' as const,
}

/** The fake's option meanings, with its calls named where this agent's bridge names them, and nowhere where Althar knows of none. */
export const meaningsAs = (agent: PermissionMeanings): PermissionMeanings => {
  const { names: _codexs, ...meanings } = codexLikeMeanings
  return { ...meanings, ...(agent.names === undefined ? {} : { names: agent.names }) }
}

export interface FakeAgentOptions {
  /** Lets a test deliver a connection failure between turns, or close ACP during one. */
  readonly sessionControls?: (controls: {
    readonly id: string
    readonly cwd: string
    readonly live: () => boolean
    readonly lose: () => Promise<void>
    readonly close: () => void
    readonly tool: (state: 'in_progress' | 'completed') => Promise<void>
  }) => void

  /** Hold `session/new` open to exercise startup timeout cleanup. */
  readonly beforeNewSession?: () => Promise<void>
  /** Called with what each `session/new` asked for, as the agent received it: its added directories and `_meta` among it. */
  readonly sessionAsked?: (params: acp.NewSessionRequest) => void
  /** Hold `initialize` open, the first thing a connection asks, to exercise the same cleanup. */
  readonly beforeInitialize?: () => Promise<void>
  /** A scripted response to a permission judgment, with the actual session settings exposed to the test. */
  readonly judgment?: (input: {
    readonly prompt: string
    readonly mode: string
    readonly model: string
    readonly effort: string
    readonly mcpServers: number
    readonly meta: Readonly<Record<string, unknown>> | undefined
    readonly askToWrite: () => Promise<string>
  }) => Promise<string>
  /** What `exit` does. The process entry point exits the process. */
  readonly exit?: () => void
  /**
   * How it offers modes: as a config option (the default, as Claude Code,
   * Codex and OpenCode do), as legacy session modes, not at all, or as a
   * config option that ignores being set.
   */
  readonly modes?: 'config' | 'legacy' | 'none' | 'stuck'
  /** Answer `initialize` with the protocol version and nothing else. */
  readonly bare?: boolean
  /** Called when a session is closed with `session/close`. */
  readonly closed?: (sessionId: string) => void
  /** Holds a session close while a test sends another input. IDs are local to the fake connection. */
  readonly beforeClose?: (sessionId: string, coordinator: boolean) => Promise<void>
  /** Called when something a session left running is stopped, with its task's id. */
  readonly stoppedBackground?: (id: string) => void
  /** Whether to refuse to stop what a session left running, as an agent that can't: asked as each stop is. */
  readonly refusesStop?: () => boolean
  /** Whether never to answer a stop of what a session left running, as an agent that hangs: asked as each stop is. */
  readonly ignoresStop?: () => boolean
  /** Called with what the client says it can do, as it initializes. */
  readonly initialized?: (capabilities: acp.ClientCapabilities | undefined) => void
  /** Leave a permission request open when the turn is cancelled, for Althar to answer. */
  readonly keepsRequests?: boolean
  /**
   * Never reports a step: a lead or a reviewer says it is done in words and
   * ends its turn without Althar's tools, every turn, as an agent whose
   * session lacks them does (OpenCode Go's, #692). The coordinator plays on.
   */
  readonly noReport?: true
  /**
   * Out of usage: every prompt fails with Claude Code's usage-limit message,
   * until `until` (in milliseconds, which the message gives as its reset), or
   * for good, saying no reset time.
   */
  readonly outOfUsage?: {
    readonly until?: number
    /** Work already done in the failed turn: emitted before its usage-limit error. */
    readonly message?: string
    /** The test holds the turn after that work, then lets it reach its limit. */
    readonly beforeLimit?: (cwd: string) => Promise<void>
  }
  /**
   * The time it is, in epoch milliseconds, which its usage's resets are read by: the clock of the runtime that started
   * it, in the same process, so a test that moves the runtime's clock moves the agent's too. The system's otherwise.
   */
  readonly now?: () => number
  /**
   * What a test holds it at (`holds`): a turn that takes a while, as `[review:slowly]`, `[lead:slowly]` and
   * `[answers-after:5s]` do, goes on once the test opens its marker's hold, or the turn is stopped, and never by itself.
   * Without, as in the app or as a process of its own, each takes its time. One that works until it is stopped, as
   * `[lead:wait]` does, never ends by itself either way: the turn is stopped, or the test opens its hold.
   */
  readonly holds?: Holds
  /**
   * Its connection, asked as each prompt starts: while it is down, every
   * prompt ends as the agents' did when theirs was (`recorded.ts`): offline
   * or given a server error, as Claude Code ends its turn, having used
   * nothing; `waits`, as Codex waits for the network, its turn not ending
   * until the connection is back, when it carries on, or it is cancelled;
   * `local`, as Codex failed for a file in its way (DEV-285): its stream
   * says it retries and then that it had an internal error, and only its
   * log, under `CODEX_HOME`, says why.
   */
  readonly connection?: () => 'offline' | 'server' | 'waits' | 'lost' | 'local' | undefined
  /**
   * Offer effort as OpenCode does: as a model's variants, with a `default`
   * that leaves it at its own. The small model has none, and a third, huge
   * model levels of its own. Put on another model, a session takes its first.
   */
  readonly variants?: boolean
  /** Models offered by this fake, for routing between makers. */
  /** `description` as an agent's own default says the model it stands for. */
  readonly models?: ReadonlyArray<{ readonly id: string; readonly name: string; readonly description?: string }>
  /** Models it fails to put a session on the first time, as Claude Code does now and then when Anthropic doesn't confirm one. */
  readonly failsOnce?: ReadonlyArray<string>
  /** Models it says yes to but doesn't put a session on: the session stays on the model it was on. */
  readonly staysOn?: ReadonlyArray<string>
  /**
   * How long it takes to make a session, in milliseconds: for what happens while an agent starts, in the app. A test holds
   * it with `beforeNewSession` instead, and lets it go on when it has seen what it looks for.
   */
  readonly slowStart?: number
  /** Whether it says it takes images in a prompt, as Claude Code, Codex and OpenCode do. True unless false. */
  readonly images?: boolean
  /** Whether it says it takes a file's words in a prompt, as Claude Code and Codex do. False unless true. */
  readonly embeddedContext?: boolean
  /**
   * Whether it says it takes words steered into a turn (`_session/steering`), as Claude Code's adapter does. False unless
   * true. It takes them only in a turn a test scripted, which says what it does with them (`steered`), and in
   * `scenarios.steered`; at any other, as at none, it says no turn could take them, so what the person sends now stops
   * that turn and goes in the next.
   */
  readonly steers?: boolean
  /**
   * How many of each session's first prompts end at once, having said nothing
   * and used no tokens, as Claude Code's do while another of its processes
   * renews the sign-in they share, or which, by their number from 1, or
   * those whose words end as a function says. It reads them all the same.
   */
  readonly blank?: number | ReadonlyArray<number> | ((prompt: string) => boolean)
  /** An option that would approve every request while on, as Copilot's `allow_all`, starting at this value. */
  readonly allowAll?: 'on' | 'off'
  /** Once it turns `allow_all` on itself, it won't be turned off again: setting it back fails. */
  readonly allowAllSticks?: boolean
  /** It says yes to setting `allow_all`, and leaves it where it was. */
  readonly allowAllStays?: boolean
  /** Once it leaves its mode by itself (`leaveMode`), it refuses to be put back in one. */
  readonly leavesForGood?: boolean
  /** Called as it is asked to set its model or effort, before it answers. */
  readonly optionAsked?: (configId: string, value: string) => void
  /** Called as it is given a prompt; an async callback holds its answer until the test lets it go on. */
  readonly promptAsked?: (prompt: string) => void | Promise<void>
  /**
   * Whether it holds its answer to a request to set its model or effort, asked while one waits: as an agent does that answers
   * one request at a time and is at its turn. It answers once this says no.
   */
  readonly holdsSets?: () => boolean
  /** What a test says each role's turns do (`script.ts`): played before anything it was sent is read. */
  readonly script?: Script
}

/** The holds a test opens, by marker, for an agent to go on from (`FakeAgentOptions.holds`). */
export interface Holds {
  /** Names only some markers; others keep their usual behaviour. Background tests use only explicitly named holds. */
  readonly has?: (marker: string) => boolean
  /** Lets what waits on the marker go on, now and from now on. */
  readonly open: (marker: string) => void
  readonly opened: (marker: string) => boolean
}

/** Holds none of which is open yet. */
export const holds = (): Holds => {
  const open = new Set<string>()
  return { open: (marker) => void open.add(marker), opened: (marker) => open.has(marker) }
}

interface SessionState {
  mode: string
  model: string
  /** Empty where the model it is on has no effort levels. */
  effort: string
  cancelled: boolean
  /** Closed with `session/close`, or its connection gone: nothing it was still at goes on. */
  closed: boolean
  stubborn: boolean
  /** It never answers a resume with a word (`silentForever`). */
  mute: boolean
  /** It ends a resumed turn normally and says nothing (`silentThenEnds`). */
  endsQuietly: boolean
  abort: AbortController | undefined
  directories: number
  mcpServers: number
  meta: Readonly<Record<string, unknown>> | undefined
  /** Where the session works, for a step that writes. */
  cwd: string
  /** What the test holds it at, if it does. */
  holds: Holds | undefined
  /** Althar's tools, when the session was given them over HTTP. */
  tools: { readonly url: string; readonly headers: Record<string, string> } | undefined
  /** The role markers the session has been given, in any turn. */
  markers: Set<string>
  /** Markers it has played once already, such as `[lead:hang-once]`. */
  played: Set<string>
  /**
   * Who it is, by the tools Althar offers it (`roleOf`), learned at its first prompt; none without them. The coordinator
   * plans what a lead's markers say, and plays none of them itself.
   */
  role: Role | undefined
  /** Commands it has run with `run`, so each is a tool call of its own. */
  runs: number
  /** Why Althar refused the last call, where its answer said so (`REFUSAL_META`), as Claude Code's adapter hands it the model. */
  told?: string | undefined
  /** What it left running, by its task's id. */
  background: Map<string, { readonly toolCallId: string; readonly outputPath?: string; readonly process?: ChildProcess }>
  /** How many commands it has left running, so each has an id of its own. */
  served: number
  /** Its approve-everything option, where it has one (`allowAll`). */
  allowAll: string | undefined
  /** It turned `allow_all` on itself, and, with `allowAllSticks`, keeps it so. */
  allowAllStuck: boolean
  /** It left its mode by itself, and, with `leavesForGood`, won't be put back. */
  leftForGood: boolean
  /** How large it last said its context is, in tokens. */
  contextSize: number
  /** How many prompts it has been given. */
  prompts: number
  /** What the prompts it did nothing with said (`blank`). */
  unread: string
  /** The scripted turn it is at, while it is at one, for words steered into it (`steers`). */
  turn: SteeredTurn | undefined
}

/** What a scripted turn was told as it went on (`steers`): words it has yet to take, and how it answers a steer. */
interface SteeredTurn {
  readonly steered: Array<string>
  /** Refuses each steer, as an adapter does whose turn ended as the words came (`{ steered: 'refuses' }`). */
  refuses: boolean
  /** How many steers it refused. */
  refused: number
}

/** What a lead's brief says where it is started again on a task that settled (the runtime's sessions/sessions.ts). */
const SETTLED_AGAIN = 'This task is settled:'

/** How the runtime's reminder to report begins, which the person's words waiting for the turn go after (the runtime's runs.ts). */
const REMINDED = /^Your (step|review) isn't done until you call Althar's /
/** The line Althar puts first in a turn to tell the time again (the runtime's `timeAgainLine`), with the blank line after it. */
const TIME_AGAIN = /^\(It is now [^\n]* on the person's computer\.\)\n\n/

/** What `bun dev` prints, coloured as Vite colours it. */
const SERVING =
  '\n  \u001b[32mVITE\u001b[39m v7.1.0  ready in 312 ms\n\n  ➜  Local:   \u001b[36mhttp://localhost:\u001b[1m5173\u001b[22m/\u001b[39m\n  ➜  Network: use --host to expose\n'

/**
 * The file beside a quiet server's output that says, a JSON line each, when
 * the fake agent spawned it, whether it listened and on which port, and how
 * it ended: what a test that waits for its port says when it gives up.
 */
export const serverSeen = (outputPath: string) => `${outputPath}.seen`

/**
 * Leaves `bun dev` running in the background (`background`), as Claude Code
 * or Codex reports it. Sent as raw notifications: ACP's schema doesn't have
 * these updates yet.
 */
const leaveRunning = async (
  sessionId: string,
  session: SessionState,
  client: acp.AgentContext,
  as: 'claude' | 'codex',
  options: { readonly exits?: boolean; readonly quiet?: boolean; readonly apart?: boolean; readonly omitOutputPath?: boolean } = {},
) => {
  const notify = (update: Record<string, unknown>) =>
    client.notify(acp.methods.client.session.update, { sessionId, update: update as unknown as acp.SessionUpdate })
  session.served += 1
  const id = `bg-${session.served}`
  const toolCallId = `serve-${session.served}`
  await notify({
    sessionUpdate: 'tool_call',
    toolCallId,
    title: 'bun dev',
    kind: 'execute',
    status: 'in_progress',
    rawInput: { command: 'bun dev' },
  })
  if (as === 'codex') {
    let server: ChildProcess | undefined
    if (options.quiet === true)
      server = spawn(process.execPath, ['-e', "require('net').createServer().listen(0, '127.0.0.1')"], { stdio: 'ignore' })
    session.background.set(id, { toolCallId, ...(server === undefined ? {} : { process: server }) })
    // Codex says it once its list of background terminals names it, after the turn, and streams its output on its tool call.
    setTimeout(
      () => {
        void notify({ sessionUpdate: 'async_task_spawned', asyncTaskId: id, name: 'bun dev', taskType: 'shell', canStop: true, toolCallId })
        if (options.quiet !== true)
          void notify({ sessionUpdate: 'tool_call_update', toolCallId, _meta: { terminal_output_delta: { data: SERVING } } })
      },
      options.quiet === true ? 1500 : 20,
    )
    return
  }
  const folder = join(tmpdir(), 'althar-fake-agent')
  mkdirSync(folder, { recursive: true })
  const outputPath = join(folder, `${sessionId}-${id}.output`)
  writeFileSync(outputPath, options.quiet === true ? '' : SERVING)
  let server: ChildProcess | undefined
  if (options.apart === true) {
    // As Claude Code starts one: a shell in a process group of its own, which runs the server; stopping it stops the shell only.
    const out = openSync(outputPath, 'a')
    server = spawn('/bin/sh', ['-c', `"${process.execPath}" -e "require('net').createServer().listen(0, '127.0.0.1')" & wait`], {
      stdio: ['ignore', out, out],
      detached: true,
    })
    server.unref()
    closeSync(out)
  } else if (options.quiet === true) {
    // A server whose output says nothing: its own process holds the file open and listens on a port it chose. Where it
    // started, on which port, and how it ended go in a file beside its output (`serverSeen`), for a test to say what it saw.
    const out = openSync(outputPath, 'a')
    const seen = serverSeen(outputPath)
    // Begun again for each: the folder is shared, and a session's name comes again in the next run.
    writeFileSync(seen, '')
    const note = (what: Record<string, unknown>) => appendFileSync(seen, `${JSON.stringify({ at: Date.now(), ...what })}\n`)
    // The file is the server's argument, never written into its code.
    const listen = `const seen = process.argv[1]; const s = require('net').createServer(); s.on('error', (e) => require('fs').appendFileSync(seen, JSON.stringify({ at: Date.now(), server: 'error', message: String(e) }) + '\\n')); s.listen(0, '127.0.0.1', () => require('fs').appendFileSync(seen, JSON.stringify({ at: Date.now(), server: 'listening', pid: process.pid, port: s.address().port }) + '\\n'))`
    server = spawn(process.execPath, ['-e', listen, seen], { stdio: ['ignore', out, out] })
    closeSync(out)
    note({ agent: 'spawned', pid: server.pid ?? null, agentPid: process.pid })
    server.on('error', (error) => note({ agent: 'spawn failed', message: String(error) }))
    server.on('exit', (code, signal) => note({ agent: 'server exited', code, signal }))
  }
  session.background.set(id, { toolCallId, outputPath, ...(server === undefined ? {} : { process: server }) })
  await notify({
    sessionUpdate: 'async_task_spawned',
    asyncTaskId: id,
    name: 'Start the dev server',
    taskType: 'shell',
    description: 'Start the dev server',
    showInTranscript: false,
    canStop: true,
    toolCallId,
  })
  if (options.omitOutputPath !== true) await notify({ sessionUpdate: 'async_task_progress', asyncTaskId: id, outputFilePath: outputPath })
  await notify({ sessionUpdate: 'tool_call_update', toolCallId, status: 'completed' })
  // Background work that isn't a command, as Claude Code reports some.
  await notify({ sessionUpdate: 'async_task_spawned', asyncTaskId: `dream-${id}`, name: 'Dreaming', taskType: 'dream', canStop: true })
  if (options.exits === true)
    setTimeout(() => {
      if (!session.background.delete(id)) return
      appendFileSync(outputPath, 'error: Port 5173 is in use\n[exited with code 1]\n')
      void notify({ sessionUpdate: 'async_task_state_update', asyncTaskId: id, state: 'failed' })
    }, 300)
}

/** What `[lead:explore]` reads, in order. */
const EXPLORED = [
  'README.md',
  'src/checkout/index.ts',
  'src/checkout/payment.ts',
  'src/checkout/retry.test.ts',
  'src/lib/http/client.ts',
  'src/lib/backoff.ts',
  'docs/payments.md',
]

/** Worktrees where a lead has stopped answering once: started afresh, it answers. Kept across sessions, as a restart makes a new one. */
const wedgedIn = new Set<string>()

/**
 * The tools a lead was told in words to call (`[lead:call <tool> <json>]`), by its worktree: each call once, so a lead handed
 * the thread so far, as a new lead is, doesn't call again what the one before it called.
 */
const calledIn = new Map<string, Set<string>>()

/** Worktrees where a lead's session has been lost once (`[lead:lost-once]`): a fresh session there carries on. */
const lostIn = new Set<string>()

/** How many more times a lead goes on its own in each worktree, as `[lead:gone-once]` and `[lead:gone-twice]` say: kept across sessions. */
const goneLeft = new Map<string, number>()

const goesOnItsOwn = (session: SessionState) => {
  if (!goneLeft.has(session.cwd)) {
    if (session.markers.has('[lead:gone-once]')) goneLeft.set(session.cwd, 1)
    else if (session.markers.has('[lead:gone-twice]')) goneLeft.set(session.cwd, 2)
    else return false
  }
  const left = goneLeft.get(session.cwd) ?? 0
  if (left === 0) return false
  goneLeft.set(session.cwd, left - 1)
  return true
}

/**
 * A lead that stalls or goes round in circles, as markers say:
 * `[lead:hang]` runs \`npm run dev\` and never ends its turn until cancelled,
 * every turn; `[lead:hang-once]` does that once. `[lead:wedge-once]` doesn't
 * stop when cancelled either, until it is started afresh. `[lead:loop]` runs a
 * failing \`npm test\` three times in a row, every turn, then waits until
 * cancelled; `[lead:loop-once]` does that once. `[lead:long-once]` stops once
 * at its output limit, `[lead:refuse]` refuses, `[lead:signed-out]` fails
 * as its account is signed out, and `[lead:lost-once]` has lost its first
 * session in its worktree. `[lead:explore]` reads
 * a few files, changes none, and works on until cancelled. Otherwise, nothing: the
 * turn goes on as it would.
 */
const playStall = async (
  session: SessionState,
  text: string,
  update: (value: acp.SessionUpdate) => Promise<void>,
): Promise<acp.PromptResponse | undefined> => {
  for (const marker of text.match(/\[(coordinator|lead|review):[a-z-]+\]/g) ?? []) session.markers.add(marker)
  const once = (marker: string) => session.markers.has(marker) && !session.played.has(marker) && session.played.add(marker) !== undefined
  /** Waits until cancelled or closed, or, stubborn, until closed: it never ends by itself. */
  const hang = async (stubborn = false) => {
    while ((stubborn || !session.cancelled) && !session.closed) await pause(10)
    return { stopReason: session.cancelled ? 'cancelled' : 'end_turn' } satisfies acp.PromptResponse
  }
  // Its first session in its worktree is lost, as claude-agent-acp drops one whose Claude Code process died, and it answers
  // the prompt as that did on 2 November 2026; the coordinator that plans it only passes the marker on.
  if (session.markers.has(session.role === 'coordinator' ? '[coordinator:lost-once]' : '[lead:lost-once]') && !lostIn.has(session.cwd)) {
    lostIn.add(session.cwd)
    throw new acp.RequestError(-32002, 'Resource not found', { sessionId: 'lost' })
  }
  if (session.markers.has('[lead:refuse]')) return { stopReason: 'refusal' }
  // The coordinator that plans it only passes the marker on.
  if (session.markers.has('[lead:signed-out]') && session.role !== 'coordinator') throw acp.RequestError.authRequired()
  if (once('[lead:long-once]')) return { stopReason: 'max_tokens' }
  if (session.markers.has('[lead:wedge-once]') && !wedgedIn.has(session.cwd)) {
    wedgedIn.add(session.cwd)
    return await hang(true)
  }
  if (session.markers.has('[lead:explore]')) {
    for (const [i, file] of EXPLORED.entries()) {
      const path = join(session.cwd, file)
      await update({
        sessionUpdate: 'tool_call',
        toolCallId: `read-${i}`,
        title: `Read ${file}`,
        kind: 'read',
        status: 'completed',
        rawInput: { path },
        locations: [{ path }],
      })
      await pause(30)
    }
    return await hang()
  }
  if (session.markers.has('[lead:hang]') || once('[lead:hang-once]')) {
    await update({
      sessionUpdate: 'tool_call',
      toolCallId: 'dev',
      title: 'npm run dev',
      kind: 'execute',
      status: 'in_progress',
      rawInput: { command: 'npm run dev' },
    })
    return await hang()
  }
  if (session.markers.has('[lead:loop]') || once('[lead:loop-once]')) {
    for (const call of ['test-1', 'test-2', 'test-3']) {
      await update({
        sessionUpdate: 'tool_call',
        toolCallId: call,
        title: 'npm test',
        kind: 'execute',
        status: 'in_progress',
        rawInput: { command: 'npm test' },
      })
      await update({
        sessionUpdate: 'tool_call_update',
        toolCallId: call,
        status: 'failed',
        rawOutput: { exitCode: 1, output: '1 failing' },
      })
    }
    return await hang()
  }
  return undefined
}

/**
 * Calls Althar's tools over the MCP server a session was given. The fake
 * plays a role when its prompt carries a marker, as a task's description or
 * the person's message can: `[coordinator:plan]` drafts and plans a task (`[coordinator:plan-small]` as a small change, reviewed
 * only once it merged; `[coordinator:plan-branch]` ending with its branch, as a prototype does; `[coordinator:plan-fails]` with a
 * plan Althar refuses, so the draft never gets one; `[coordinator:plan-another-fails]` drafts a second after it, in the same
 * turn, whose plan Althar refuses; `[coordinator:plan-prototype]` from the Prototype preset, its lead on
 * the large model), `[coordinator:discard]` discards each task named `[discard:<slug>]`,
 * passing on the `[lead:…]` and `[review:…]` markers it was given
 * (`[coordinator:plan-effort]` puts its lead on the large model at high
 * effort; `[after:<slug>]` makes it wait for that task), and `[coordinator:start]` starts one at once, without a plan;
 * `[coordinator:review]` starts a review of the pull request whose link the
 * person gave, `[coordinator:artifact]` starts an artifact (with the lead markers it is given), `[coordinator:keep-note]` keeps what the person said
 * before it as one of the project's notes, and `[coordinator:automate]`
 * proposes the release notes automation, every Friday at 16:00;
 * `[lead:finish]` finishes the step, and so does being told to carry on with
 * it after, with `[lead:answered]` saying it only answered the person; asked to,
 * `[lead:wait-for-person]` asks the person a question with `wait_for_person`
 * and ends its turn, then finishes once their answer comes; asked to, `[lead:make-change]` makes its quick task a change
 * first, reviewed by Codex and ending in a draft pull request, or with no
 * review (`[lead:make-change-alone]`), and without `[lead:finish]` ends its
 * turn there; told `[lead:call <tool> <json>]`, it calls that tool with those arguments, once each, as a lead does what
 * the person says (change_part, change_lead, ship_task); `[review:pass]` and `[review:findings]`
 * report a review. Settling findings, it writes a file and commits it, so
 * the change changes, and finishes; a later review round passes. The session remembers its
 * markers: `[review:always]` finds something every round, and
 * `[lead:set-aside]` settles without changing anything, `[lead:decline-quietly]` changes something and sets each finding aside with no reason, and `[lead:leave-open]` settles only the first finding it is given. `[lead:wait]` works
 * until it is stopped, and so does `[review:wait]` reviewing, or `[review:wait-later]` from its second round (a check of the fixes, or a Ship's review): never ending
 * by itself, but only when its turn is cancelled, its session closed, or the test opens the marker's hold;
 * `[review:slowly]` takes some seconds before it reports, long enough for what it reviews for to change meanwhile;
 * `[lead:settle-quietly]` settles without reporting; `[lead:fix-tiny]` settles with one line in README.md, the file
 * `[review:findings]` names, a fix too small to be checked again; `[lead:fix-untracked]` also leaves an untracked picture as evidence;
 * `[lead:fix-binary]` changes that named file as binary;
 * `[lead:fix-elsewhere]` names a commit from before the round as its fix. `[lead:slowly]` takes some
 * seconds over what it was asked before it plays its part. Either takes until a test opens its hold instead, where
 * the test holds it (`FakeAgentOptions.holds`).
 * `[lead:edit]` commits a change when it finishes, as a lead is asked to; `[lead:nothing]` says it built
 * nothing, so a task with a review runs none;
 * `[lead:scratch]` leaves a scratch file lying about too, and deletes it when
 * Althar refuses its report for it; `[lead:evidence]` saves a screenshot in
 * the worktree, uncommitted, and finishes with it, a test run and something
 * it couldn't try, and settling, a new run and nothing left untried.
 * Asked in words with `[lead:show]`, it shows two screenshots in the thread
 * with show_pictures, whether a step is open or not.
 * Finishing, it says what the task built, and says it again settling a
 * review that changed the work (with `[lead:built-unsaid]`, only once Althar
 * refuses its report without it); set aside, it leaves what it said standing.
 * Asked for its pull request's description in the repository's template, it
 * fills it in, ticking a box it shouldn't. Told its checks failed, `[lead:fix]` commits a fix and
 * says again what the task built, `[lead:fix-more]` commits other work after it,
 * `[lead:fix-late]` leaves the full tests running and commits it once they
 * end, and `[lead:fix-hold]` works on after it until it is interrupted. Asked to "push pls" once its pull request is open,
 * `[lead:push]` commits what it has and asks the person to push it; asked to "tidy pls", `[lead:commit]` commits and ends its
 * turn, asking no one to push it; asked to "bring main in pls", `[lead:merge-main]` merges origin/main, keeping both sides of
 * a conflict, and commits the merge ("and tidy" commits other work after it). Asked to bring its branch up to date, `[lead:resolve]`
 * merges what it was told to, keeps both sides of each conflict and commits
 * the merge; `[lead:resolve-more]` does too, then commits other work on top
 * of it in two commits; `[lead:resolve-fix]` commits one fix on top of the
 * merge; `[lead:resolve-fails]` can't, and says so; `[lead:resolve-wait]`
 * works at it until it is interrupted or stopped, and `[lead:resolve-hold]`
 * does so once it has committed the merge. `[lead:resolve-forgets]` settles
 * the merge but ends its turn without committing it, and commits it when
 * told that is all that is left. `[lead:resolve-tests]` settles it, leaves
 * the full tests running in the background and ends its turn with the merge
 * uncommitted; when they end it is woken, as Claude Code wakes an agent, and
 * commits the merge outside a turn; `[lead:resolve-tests-fix]` then commits
 * a fix the tests found too, and `[lead:resolve-tests-hang]` has tests that
 * never end. `[lead:resolve-tests-codex]` has Codex say the tests are running
 * just after its turn, `[lead:resolve-tests-slow]` is slow to be woken by
 * them (`[lead:resolve-tests-again]` leaves more running once woken, `[lead:resolve-tests-output]` too, after they print once more), and `[lead:resolve-tests-url]` has tests that print a local address. Asked to plan a
 * change with a link in it, the coordinator drafts the task from that issue.
 */
/** What the fake says its task built when it finishes, and again once settling a review changed it. */
export const BUILT = 'Checkout retries once when the payment call fails, in `src/checkout.ts`. Try a checkout with the network off.'
export const BUILT_SETTLED =
  'Checkout retries once when the payment call fails, in `src/checkout.ts`, and the README heading names it. Try a checkout with the network off.'
/** A long proposal and its questions, as the lead that compacted the ADRs wrote them on the way. */
export const POINTED_PROPOSAL = [
  '## Proposal: twelve current-state decisions',
  '',
  ...Array.from(
    { length: 12 },
    (_, index) => `${index + 1}. Decision ${index + 1}: what holds today, folding the ADRs that led to it, with their dates.`,
  ),
].join('\n')
export const POINTED_QUESTIONS = [
  '## Questions',
  '',
  ...Array.from({ length: 17 }, (_, index) => `${index + 1}. Question ${index + 1}: keep its history, or only where it stands now?`),
].join('\n')
/** The description it writes for the task's pull request, where the repository has no template. */
export const DESCRIBED =
  'Checkout gave up on the first failed payment call, so a dropped connection lost the order. It now retries once before it says the payment failed.'
/** What it says the task built once it fixed a failed check, after its plan was done. */
export const BUILT_FIXED =
  'Checkout retries once when the payment call fails, in `src/checkout.ts`, and its check passes again. Push the fix.'

/**
 * Git as the fake runs it: as its own author, and asynchronously, so a fake running in the runtime's process doesn't
 * stop it while git runs, as an agent's own git never would.
 */
const gitIn = async (cwd: string, ...args: Array<string>) =>
  (await run('git', ['-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', ...args], { cwd })).stdout

/** Writes a line to a file in the worktree and commits it, as a lead commits as it goes. */
const commitIn = async (cwd: string, file: string, message: string) => {
  appendFileSync(join(cwd, file), `${file.replace(/\.txt$/, '')}\n`)
  await gitIn(cwd, 'add', '-A')
  await gitIn(cwd, 'commit', '-q', '-m', message)
}

/** Keeps both sides of each conflict git left in the worktree: its markers' lines go, what was between them stays. */
const keepBoth = async (cwd: string) => {
  for (const file of (await gitIn(cwd, 'diff', '--name-only', '--diff-filter=U')).split('\n').filter((line) => line !== '')) {
    const lines = readFileSync(join(cwd, file), 'utf8').split('\n')
    writeFileSync(join(cwd, file), lines.filter((line) => !/^(<<<<<<<|=======|>>>>>>>)( |$)/.test(line)).join('\n'))
  }
}

/** Merges a branch into the worktree's, keeping both sides of each conflict, and commits the merge. */
const resolveIn = async (cwd: string, ref: string) => {
  try {
    await gitIn(cwd, 'merge', '-q', '--no-edit', ref)
  } catch {
    await keepBoth(cwd)
    await gitIn(cwd, 'add', '-A')
    await gitIn(cwd, 'commit', '-q', '--no-edit')
  }
}

/** Merges a branch into the worktree's and settles each conflict as `resolveIn` does, but leaves the merge uncommitted: staged, with the merge under way. */
const settleIn = async (cwd: string, ref: string) => {
  try {
    await gitIn(cwd, 'merge', '-q', '--no-edit', '--no-commit', '--no-ff', ref)
  } catch {
    await keepBoth(cwd)
  }
  await gitIn(cwd, 'add', '-A')
}

/** Commits the merge settled under way. */
const commitMergeIn = (cwd: string) => gitIn(cwd, 'commit', '-q', '--no-edit')

/**
 * Leaves the full tests running in the background, as Claude Code reports a
 * command it sends there. After `lasts` milliseconds they end (never, with
 * no `lasts`), and Claude Code wakes the agent as it does: outside any
 * prompt it speaks and makes a call, `then` done in it, and speaks again.
 * `reportsAfter` says it that many milliseconds after the turn, as Codex
 * does; `wakesAfter` has the agent slow to speak once they end, and `prints`
 * is what they print as they run.
 */
const leaveTests = async (
  sessionId: string,
  session: SessionState,
  client: acp.AgentContext,
  plan: {
    readonly lasts?: number
    readonly commits?: () => Promise<void>
    readonly reportsAfter?: number
    readonly wakesAfter?: number
    readonly prints?: string
    readonly printsAfterEnd?: boolean
    readonly again?: boolean
  },
) => {
  // Explicit background holds leave the ordinary turn holds alone. A test can report a job after its turn
  // has ended, or keep it running while it advances the runtime's clock beyond the report window.
  const later = (marker: string, milliseconds: number, run: () => void) => {
    const held = session.holds?.has?.(marker) === true ? session.holds : undefined
    if (held === undefined) {
      setTimeout(run, milliseconds).unref()
      return
    }
    void (async () => {
      while (!session.closed && !held.opened(marker)) await pause(10)
      if (!session.closed) run()
    })()
  }
  const notify = (update: Record<string, unknown>) =>
    client.notify(acp.methods.client.session.update, { sessionId, update: update as unknown as acp.SessionUpdate })
  session.served += 1
  const id = `tests-${session.served}`
  const toolCallId = `tests-call-${session.served}`
  await notify({
    sessionUpdate: 'tool_call',
    toolCallId,
    title: 'bun run test',
    kind: 'execute',
    status: 'in_progress',
    rawInput: { command: 'bun run test' },
  })
  const folder = join(tmpdir(), 'althar-fake-agent')
  mkdirSync(folder, { recursive: true })
  const outputPath = join(folder, `${sessionId}-${id}.output`)
  writeFileSync(outputPath, `running the full tests\n${plan.prints ?? ''}`)
  const report = async () => {
    session.background.set(id, { toolCallId, outputPath })
    await notify({
      sessionUpdate: 'async_task_spawned',
      asyncTaskId: id,
      name: 'Run the full tests',
      description: 'Run the full tests',
      taskType: 'shell',
      showInTranscript: false,
      canStop: true,
      toolCallId,
    })
    await notify({ sessionUpdate: 'async_task_progress', asyncTaskId: id, outputFilePath: outputPath })
    await notify({ sessionUpdate: 'tool_call_update', toolCallId, status: 'completed' })
    if (plan.lasts === undefined) return
    later('[tests:complete]', plan.lasts, () => {
      // Stopped meanwhile, they have ended already.
      if (!session.background.delete(id)) return
      appendFileSync(outputPath, 'all passed\n[exited with code 0]\n')
      void (async () => {
        await notify({ sessionUpdate: 'async_task_state_update', asyncTaskId: id, state: 'completed' })
        // What it printed last, on its own call, as Codex streams it: not the agent speaking.
        if (plan.printsAfterEnd === true)
          await notify({ sessionUpdate: 'tool_call_update', toolCallId, _meta: { terminal_output_delta: { data: 'all passed\n' } } })
        if (plan.commits === undefined) return
        if (plan.wakesAfter !== undefined) await pause(plan.wakesAfter)
        // Woken, it leaves more tests running, outside any turn Althar sent.
        if (plan.again === true) {
          await leaveTests(sessionId, session, client, { lasts: 100 })
          await pause(300)
        }
        const call = `${toolCallId}-woken`
        await notify({ sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: 'The tests finished. ' } })
        await notify({
          sessionUpdate: 'tool_call',
          toolCallId: call,
          title: 'git commit',
          kind: 'execute',
          status: 'in_progress',
          rawInput: { command: 'git commit' },
        })
        await plan.commits()
        await notify({ sessionUpdate: 'tool_call_update', toolCallId: call, status: 'completed' })
        await notify({ sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: 'Committed.' } })
      })()
    })
  }
  if (plan.reportsAfter === undefined) await report()
  else later('[tests:report]', plan.reportsAfter, () => void report())
}

/**
 * A turn that takes a while: `milliseconds`, or until the test opens the marker's hold where it holds the agent
 * (`FakeAgentOptions.holds`); either way only until the turn is stopped.
 */
const takesAWhile = async (session: SessionState, marker: string, milliseconds: number) => {
  const held = session.holds?.has?.(marker) === false ? undefined : session.holds
  if (held === undefined) for (let waited = 0; !session.cancelled && waited < milliseconds; waited += 10) await pause(10)
  else while (!session.cancelled && !held.opened(marker)) await pause(10)
}

/**
 * Works until it is stopped: until its turn is cancelled or its session closed, or, where the test holds it
 * (`FakeAgentOptions.holds`), the test opens the marker's hold. Never by itself, so no test waits out a time of the fake's
 * for a turn to end: one that wants it over stops it, or opens its hold.
 */
const untilStopped = async (session: SessionState, marker: string) => {
  while (!session.cancelled && !session.closed && session.holds?.opened(marker) !== true) await pause(10)
}

/** A client of the MCP server a session was given, for Althar's tools; its caller closes it. */
const toolsClient = async (tools: NonNullable<SessionState['tools']>) => {
  const client = new Client({ name: 'fake-agent', version: '1.0.0' })
  const transport = new StreamableHTTPClientTransport(new URL(tools.url), { requestInit: { headers: tools.headers } })
  // The SDK's transport types its optional fields loosely, which strict optional types reject.
  await client.connect(transport as Parameters<typeof client.connect>[0])
  return client
}

/**
 * Learns who a session is at its first prompt, by the tools Althar offers it (`roleOf`), never by what it was told. Where
 * they can't be listed, the prompt fails, saying so, rather than play a role it guessed.
 */
const learnRole = async (session: SessionState) => {
  if (session.tools === undefined || session.role !== undefined) return
  try {
    const client = await toolsClient(session.tools)
    try {
      session.role = roleOf(new Set((await client.listTools()).tools.map((tool) => tool.name)))
    } finally {
      await client.close()
    }
  } catch (error) {
    throw acp.RequestError.internalError({ details: `The fake agent couldn't list Althar's tools to know its role: ${String(error)}` })
  }
}

/** Whether a session judges a permission request: started with no tools at all, as its definition's judge asks (`fake: { tools: [] }`). */
const judges = (session: SessionState) => {
  const fake = session.meta?.['fake']
  return typeof fake === 'object' && fake !== null && 'tools' in fake && Array.isArray(fake.tools) && fake.tools.length === 0
}

/**
 * Plays a turn a test scripted (`script.ts`) for a session of this role: each act in order, then the turn's end, keeping
 * what it was given and what each call was answered, and where a call went otherwise than its act says. It reads nothing
 * it was sent; a call's input the test makes of it is the test's reading.
 */
const playTurn = async (
  session: SessionState,
  role: Role,
  turn: Turn,
  given: string,
  script: Script,
  aloud: {
    readonly say: (said: string) => Promise<void>
    readonly step: (title: string) => Promise<void>
    /** Closes its connection, as an agent that crashes goes. */
    readonly gone: () => void
    /** Sends a session update of its own, such as a tool call. */
    readonly update: (update: Record<string, unknown>) => Promise<void>
    /** Leaves `bun dev` running in the background, as Claude Code does. */
    readonly serve: () => Promise<void>
    /** Asks permission for a tool call: the option chosen, or `cancelled` or `withdrawn`. */
    readonly ask: (toolCall: acp.ToolCallUpdate, offered: Array<acp.PermissionOption>) => Promise<string>
  },
): Promise<acp.PromptResponse> => {
  script.given.push({ role, prompt: given })
  const client = session.tools === undefined || !turn.some((act) => 'call' in act) ? undefined : await toolsClient(session.tools)
  // Words steered into it go in, for a `steered` act to take; those none took it answers before it ends, as claude-agent-acp
  // settles a turn only once a result answers them.
  const steering: SteeredTurn = { steered: [], refuses: false, refused: 0 }
  session.turn = steering
  let asked = 0
  try {
    for (const act of turn) {
      if ('say' in act) await aloud.say(act.say)
      else if ('uses' in act) await aloud.step(act.uses)
      else if ('call' in act) {
        if (client === undefined) throw acp.RequestError.internalError({ details: `No tools to call ${act.call} with` })
        const input = typeof act.input === 'function' ? act.input(given) : act.input
        if (act.asks !== undefined) {
          // As codex-acp 2.18.0 asks for an MCP tool: the call marked as one, its input the call itself, and the request its
          // id alone. As Antigravity's server 1.3.0 does: server and tool in `_meta.mcp`, the same on the request.
          const toolCallId = `${act.asks}-mcp-${++asked}`
          const toolCall =
            act.asks === 'codex'
              ? {
                  toolCallId,
                  title: `althar: ${act.call}`,
                  kind: act.kind ?? ('execute' as const),
                  rawInput: { server: 'althar', tool: act.call, arguments: { ...input } },
                  _meta: { is_mcp_tool_call: true },
                }
              : {
                  toolCallId,
                  title: `althar_${act.call}`,
                  kind: act.kind ?? ('other' as const),
                  rawInput: { arguments: { ...input }, ...input },
                  _meta: { mcp: { tool: act.call, server: 'althar' }, is_mcp_tool_call: true },
                }
          await aloud.update({ sessionUpdate: 'tool_call', ...toolCall, status: 'pending' })
          const chosen = await aloud.ask(act.asks === 'codex' ? { toolCallId, kind: toolCall.kind, status: 'pending' } : toolCall, [
            { optionId: 'allow_once', name: 'Allow', kind: 'allow_once' },
            { optionId: 'allow_session', name: 'Allow for this session', kind: 'allow_always' },
            { optionId: 'allow_always', name: 'Always allow', kind: 'allow_always' },
            { optionId: 'cancel', name: 'Cancel', kind: 'reject_once' },
          ])
          if (!chosen.startsWith('allow')) {
            await aloud.update({ sessionUpdate: 'tool_call_update', toolCallId: toolCall.toolCallId, status: 'failed' })
            const answer = session.told ?? `Not allowed: ${chosen}`
            script.answered.push({ role, call: act.call, answer, refused: true })
            if (act.refused !== true) script.wrong.push(`The ${role}'s ${act.call} was refused: ${answer}`)
            continue
          }
        }
        const result = await client.callTool({ name: act.call, arguments: { ...input } })
        const content = Array.isArray(result.content) ? result.content : []
        const answer = content
          .map((part) => (typeof part === 'object' && part !== null && 'text' in part ? String(part.text) : ''))
          .join('')
        const refused = result.isError === true
        script.answered.push({ role, call: act.call, answer, refused })
        if (refused !== (act.refused === true))
          script.wrong.push(`The ${role}'s ${act.call} was ${refused ? `refused: ${answer}` : 'answered, not refused'}`)
      } else if ('run' in act) {
        const toolCall = {
          toolCallId: `codex-command-${++asked}`,
          title: act.run,
          kind: 'execute' as const,
          rawInput: { command: act.run },
        }
        await aloud.update({ sessionUpdate: 'tool_call', ...toolCall, status: 'pending' })
        const chosen = await aloud.ask(toolCall, [
          { optionId: 'allow_once', name: 'Yes, proceed', kind: 'allow_once' },
          {
            optionId: 'accept_execpolicy_amendment',
            name: `Yes, and don't ask again for commands that start with \`${act.run}\``,
            kind: 'allow_always',
          },
          { optionId: 'cancel', name: 'No, and tell Codex what to do differently', kind: 'reject_once' },
        ])
        const allowed = chosen.startsWith('allow') || chosen.startsWith('accept')
        await aloud.update({ sessionUpdate: 'tool_call_update', toolCallId: toolCall.toolCallId, status: allowed ? 'completed' : 'failed' })
        script.answered.push({ role, call: act.run, answer: chosen, refused: !allowed })
        if (allowed === (act.refused === true))
          script.wrong.push(`The ${role}'s \`${act.run}\` was ${allowed ? 'allowed, not refused' : `refused: ${chosen}`}`)
        // Its cancel aborts its turn, as Codex's does; withdrawn, the turn was cancelled. Declined, it carries on.
        if (chosen === 'cancel' || chosen === 'cancelled' || chosen === 'withdrawn') return { stopReason: 'cancelled' }
      } else if ('steered' in act) {
        steering.refuses = act.steered === 'refuses'
        const refused = steering.refused
        while (
          !session.cancelled &&
          !session.closed &&
          (act.steered === 'refuses' ? steering.refused === refused : steering.steered.length === 0)
        )
          await pause(10)
        steering.refuses = false
        if (session.cancelled || session.closed) return { stopReason: 'cancelled' }
        for (const words of steering.steered.splice(0)) script.given.push({ role, prompt: words, steered: true })
      } else if ('serve' in act) await aloud.serve()
      else if ('commit' in act) await commitIn(session.cwd, act.commit, act.message ?? `Change ${act.commit}`)
      else if ('merge' in act) await resolveIn(session.cwd, act.merge)
      else if ('end' in act) return { stopReason: act.end }
      else if (act.fail === 'gone') {
        aloud.gone()
        return { stopReason: 'end_turn' }
      } else if (act.fail === 'signed-out') throw acp.RequestError.authRequired()
      else if (act.fail === 'usage-limit') throw new acp.RequestError(-32603, 'Claude AI usage limit reached')
      else if (act.fail === 'lost') throw new acp.RequestError(-32002, 'Resource not found', { sessionId: 'lost' })
      else throw new acp.RequestError(-32603, API_ERROR_MESSAGE)
    }
    return { stopReason: 'end_turn' }
  } finally {
    if (session.turn === steering) session.turn = undefined
    for (const words of steering.steered.splice(0)) script.given.push({ role, prompt: words, steered: true })
    await client?.close()
  }
}

const playRole = async (
  session: SessionState,
  text: string,
  serve: (how: { readonly exits: boolean; readonly apart: boolean; readonly omitOutputPath: boolean }) => Promise<void>,
  tests: (plan: {
    readonly lasts?: number
    readonly commits?: () => Promise<void>
    readonly reportsAfter?: number
    readonly wakesAfter?: number
    readonly prints?: string
    readonly printsAfterEnd?: boolean
    readonly again?: boolean
  }) => Promise<void> = () => Promise.resolve(),
  /** A session update of its own, in the thread as the turn goes, such as a tool call it streams. */
  update?: (update: Record<string, unknown>) => Promise<void>,
  /** Told what each of its calls was answered, and whether it was refused. */
  heard: (call: string, answer: string, refused: boolean) => void = () => undefined,
): Promise<string | undefined> => {
  for (const marker of text.match(/\[(coordinator|lead|review):[a-z-]+\]/g) ?? []) session.markers.add(marker)
  // A later round of review: told to check the fixes, or to read a Ship. Told in its brief too, as a reviewer started afresh
  // for it is: the words say it wherever they stand.
  const laterRound = text.includes('A check of the fixes, not another review.') || text.includes('More to review. The person ships')
  const asked =
    session.markers.size > 0 ||
    text.includes('Settle each') ||
    laterRound ||
    text.startsWith('More to review') ||
    text.includes('[lead:call ')
  if (session.tools === undefined || !asked) return undefined
  const client = await toolsClient(session.tools)
  try {
    const available = new Set((await client.listTools()).tools.map((tool) => tool.name))
    // Whether the last call was refused: streamed, a refused call ends failed, as an agent's does.
    let refused = false
    const call = async (name: string, args: Record<string, unknown>) => {
      const result = await client.callTool({ name, arguments: args })
      refused = result.isError === true
      const content = Array.isArray(result.content) ? result.content : []
      const answer = content.map((part) => (typeof part === 'object' && part !== null && 'text' in part ? String(part.text) : '')).join('')
      heard(name, answer, refused)
      return answer
    }
    /*
     * One of Althar's tools called as Claude Code calls it, its input streamed: the call first with nothing in it, then its
     * input again each time a field is written, then its answer. `[coordinator:slowly]` writes each field over a while, as a
     * model does, so the card drafting shows; otherwise it goes quickly.
     */
    let streamed = 0
    const callStreamed = async (name: string, args: Record<string, unknown>) => {
      if (update === undefined) return await call(name, args)
      const toolCallId = `althar-${name}-${++streamed}`
      const meta = { claudeCode: { toolName: `mcp__althar__${name}` } }
      const pace = text.includes('[coordinator:slowly]') ? 1200 : 15
      await update({
        sessionUpdate: 'tool_call',
        toolCallId,
        title: `mcp__althar__${name}`,
        kind: 'other',
        status: 'pending',
        rawInput: {},
        _meta: meta,
      })
      const fields = Object.entries(args)
      for (let i = 1; i < fields.length; i++) {
        await pause(pace)
        await update({ sessionUpdate: 'tool_call_update', toolCallId, rawInput: Object.fromEntries(fields.slice(0, i)), _meta: meta })
      }
      await pause(pace)
      await update({ sessionUpdate: 'tool_call_update', toolCallId, status: 'in_progress', rawInput: args, _meta: meta })
      const answer = await call(name, args)
      await update({
        sessionUpdate: 'tool_call_update',
        toolCallId,
        status: refused ? 'failed' : 'completed',
        content: [{ type: 'content', content: { type: 'text', text: answer } }],
        _meta: meta,
      })
      return answer
    }
    // A lead's helper (ADR-087) has no step to finish: it does what its brief's markers say in its folder, slowly
    // (`[lead:slowly]`), writing a file (`[lead:write]`) or committing one (`[lead:commit]`), and its last words are its result.
    if (session.role === 'helper') {
      if (text.includes('[lead:slowly]')) await takesAWhile(session, '[lead:slowly]', 6_000)
      if (text.includes('[lead:write]')) appendFileSync(join(session.cwd, 'draft.md'), 'A first draft.\n')
      if (text.includes('[lead:commit]')) await commitIn(session.cwd, 'change.txt', 'Change it')
      return `Done in ${session.cwd}: what I was asked is there.`
    }
    if (available.has('report_review')) {
      // Reviews until it is stopped: for a review cut short in the middle; or, `[review:wait-later]`, a later round.
      const later = session.markers.has('[review:wait-later]') && laterRound
      if (session.markers.has('[review:wait]') || later) {
        await untilStopped(session, later ? '[review:wait-later]' : '[review:wait]')
        return 'Stopped reviewing.'
      }
      if (session.markers.has('[review:slowly]')) await takesAWhile(session, '[review:slowly]', 3_000)
      if (session.markers.has('[review:always]'))
        return await call('report_review', {
          verdict: 'changes_requested',
          summary: 'Still not right.',
          findings: [
            { severity: 'minor', claim: 'Name it better.' },
            { severity: 'nit', file: 'README.md', claim: 'A typo.' },
          ],
        })
      if (text.includes('[review:findings]') && !laterRound)
        return await call('report_review', {
          verdict: 'changes_requested',
          summary: 'The heading needs fixing.',
          findings: [{ severity: 'major', file: 'README.md', line: 1, claim: 'The heading is wrong.' }],
        })
      // A round of work after the plan is reviewed for what changed since, as a later round is.
      if (text.includes('[review:') || laterRound || text.startsWith('More to review'))
        return await call('report_review', { verdict: 'pass', summary: 'The change holds.' })
      return undefined
    }
    if (available.has('finish_step')) {
      // A lead that takes a while over what it was asked, `[lead:slowly]`: long enough to be seen at work.
      if (text.includes('[lead:slowly]')) await takesAWhile(session, '[lead:slowly]', 6_000)
      // A lead that leaves a dev server running, once, then carries on as its other markers say.
      if (text.includes('[lead:serve') && !session.played.has('[lead:serve]')) {
        session.played.add('[lead:serve]')
        const omitOutputPath = text.includes('[lead:serve-apart-without-output]')
        await serve({
          exits: text.includes('[lead:serve-exits]'),
          apart: omitOutputPath || text.includes('[lead:serve-apart]'),
          omitOutputPath,
        })
      }
      // What a plain task's lead does in the turn it is asked, where the words it was given say so: writes a file in the
      // repository and leaves it uncommitted (`[lead:write]`), commits one on whatever its worktree is on (`[lead:commit]`),
      // or keeps a sketch in its scratch folder, which git ignores (`[lead:sketch]`). Without `[lead:finish]`, its turn ends there.
      const writes = text.includes('[lead:write]')
      const commits = text.includes('[lead:commit]')
      const sketches = text.includes('[lead:sketch]')
      if (writes) appendFileSync(join(session.cwd, 'draft.md'), 'A first draft.\n')
      if (commits) await commitIn(session.cwd, 'change.txt', 'Change it')
      if (sketches) {
        mkdirSync(join(session.cwd, '.althar', 'scratch'), { recursive: true })
        writeFileSync(join(session.cwd, '.althar', 'scratch', 'sketch.html'), '<p>A sketch.</p>\n')
      }
      if ((writes || commits || sketches) && !text.includes('[lead:finish]')) return 'Did it, without reporting.'
      // Asked in these words to make its quick task a real change, it does, and carries on as its other markers say.
      if (text.includes('[lead:make-change') && available.has('make_it_a_change')) {
        const made = await call('make_it_a_change', {
          title: 'Make the sketch real',
          review: text.includes('[lead:make-change-alone]') ? null : { agent: 'codex' },
          output: 'draft',
        })
        if (!text.includes('[lead:finish]')) return made
      }
      // Asked in these words to make work with no review real, it offers its task a review, as a line the person answers.
      if (text.includes('[lead:offer-review]') && available.has('offer_review')) {
        const offered = await call('offer_review', {})
        if (!text.includes('[lead:finish]')) return offered
      }
      // Told in words to change something, `[lead:call <tool> <json>]` (change_part, change_lead, ship_task…), it calls that tool
      // with those arguments, as an agent does what the person said, once each, and says what each answered.
      const calls = [...text.matchAll(/\[lead:call ([a-z_]+)(?: (\{.*?\}))?\]/g)]
      if (calls.length > 0) {
        const done = calledIn.get(session.cwd) ?? new Set<string>()
        calledIn.set(session.cwd, done)
        const answers: Array<string> = []
        for (const [marker, name, args] of calls) {
          if (name === undefined || done.has(marker) || !available.has(name)) continue
          done.add(marker)
          answers.push(await call(name, args === undefined ? {} : (JSON.parse(args) as Record<string, unknown>)))
        }
        // With `[lead:wait]` too, it works on after its calls, as a lead does with a helper beside it.
        if (answers.length > 0 && !text.includes('[lead:finish]') && !text.includes('[lead:wait]')) return answers.join('\n')
      }
      // Told in these words to move its task on (`[lead:task-done]`, `[lead:task-keep]`, `[lead:task-discard]`), it does, and says what it was told.
      const moved = /\[lead:task-(done|keep|discard)\]/.exec(text)?.[1]
      if (moved !== undefined && available.has('settle_task')) return await call('settle_task', { how: moved })
      // Asked to show something, `[lead:show]`, it takes two screenshots into a folder git ignores and shows them in the thread,
      // step or no step.
      if (text.includes('[lead:show]') && available.has('show_pictures')) {
        mkdirSync(join(session.cwd, '.althar', 'scratch', 'shots'), { recursive: true })
        for (const name of ['before.png', 'after.png'])
          writeFileSync(join(session.cwd, '.althar', 'scratch', 'shots', name), Buffer.from(SCREENSHOT_PNG, 'base64'))
        await call('show_pictures', {
          pictures: [
            { path: '.althar/scratch/shots/before.png', caption: 'Checkout before the retry: the payment fails once' },
            { path: '.althar/scratch/shots/after.png', caption: 'Checkout after the retry: it goes through' },
          ],
        })
        return 'Those are the two states.'
      }
      // Asked to start an artifact (`[lead:artifact]`), it starts one whose own chat draws the store screenshots, and without
      // `[lead:finish]` ends its turn there, its step not done.
      if (text.includes('[lead:artifact]') && available.has('start_artifact')) {
        const started = await call('start_artifact', {
          title: 'Store screenshots',
          request: 'Screenshots for the store listing. [lead:canvas-store]',
          lead: { agent: 'claude-code' },
        })
        if (!text.includes('[lead:finish]')) return started
      }
      // Asked to draw (`[lead:canvas]`), it writes three of the project's canvases in its folder and publishes them (ADR-104):
      // a document of directions with a diagram in it, a chart as an SVG, and a page of the sign-in, which opens beside it.
      // Asked again (`[lead:canvas-again]`), it gets the directions, reads what the person said on them, changes them in
      // answer, publishes the next version and resolves what it answered. `[lead:canvas-list]` lists the project's canvases.
      if (text.includes('[lead:canvas') && available.has('canvas_publish')) {
        const said: Array<string> = []
        const told = async (name: string, args: Record<string, unknown>) => {
          const answer = await call(name, args)
          said.push(`${name}: ${answer}`)
          return answer
        }
        const draw = (name: string, files: Readonly<Record<string, string | Uint8Array>>) => {
          for (const [path, words] of Object.entries(files)) {
            mkdirSync(join(session.cwd, '.althar', 'canvases', name, ...path.split('/').slice(0, -1)), { recursive: true })
            writeFileSync(join(session.cwd, '.althar', 'canvases', name, ...path.split('/')), words)
          }
        }
        if (text.includes('[lead:canvas-list]')) return await told('canvas_list', {})
        // Asked for a file of its folder (`[lead:canvas-file plan.pdf]`), it publishes that file as it is.
        const given = /\[lead:canvas-file ([^\]]+)\]/.exec(text)?.[1]
        if (given !== undefined) {
          const name = given.replace(/\.\w+$/, '')
          mkdirSync(join(session.cwd, '.althar', 'canvases', name), { recursive: true })
          writeFileSync(join(session.cwd, '.althar', 'canvases', name, given), readFileSync(join(session.cwd, given)))
          return await told('canvas_publish', { name })
        }
        // Asked for boards (`[lead:canvas-boards]`), it lays out a canvas of boards: two pages of designs side by side, each
        // board a page of the canvas at its own size, sharing one stylesheet.
        if (text.includes('[lead:canvas-boards]')) {
          draw('gift-a-class', CANVAS_BOARDS)
          await told('canvas_publish', { name: 'gift-a-class', title: 'Gift a class', note: 'Three directions, and the receipt' })
          return said.join('\n\n')
        }
        // Asked for tall ones (`[lead:canvas-tall]`), three boards taller than the panel shows, two pages and a picture.
        if (text.includes('[lead:canvas-tall]')) {
          draw('gift-screens', CANVAS_TALL)
          await told('canvas_publish', { name: 'gift-screens', title: 'Gift screens', note: 'The three screens, full height' })
          return said.join('\n\n')
        }
        // Asked for store screenshots (`[lead:canvas-store]`), phone screens at the store's points, three times over in pixels,
        // and the app's mark as an SVG board.
        if (text.includes('[lead:canvas-store]')) {
          draw('store-screens', CANVAS_STORE)
          await told('canvas_publish', { name: 'store-screens', title: 'Store screens', note: 'The screenshots, and the mark' })
          return said.join('\n\n')
        }
        if (text.includes('[lead:canvas-open]')) {
          const answer = await told('canvas_open', { name: 'sign-in' })
          return `${answer} The repository also has a \`README.md\`.`
        }
        if (text.includes('[lead:canvas-again]')) {
          await told('canvas_get', { name: 'sign-in' })
          const read = await told('canvas_read', { name: 'sign-in' })
          const open = [...read.matchAll(/\[(ccm_[0-9a-f]{32})\]/g)].map((found) => found[1] ?? '')
          draw('sign-in', {
            'README.md': CANVAS_DIRECTIONS.replace(
              '- **C, guided:**',
              '- **B, split:** the picture now on the left, as asked.\n- **C, guided:**',
            ),
          })
          await told('canvas_publish', { name: 'sign-in', note: 'The picture on the left, as asked' })
          if (open.length > 0)
            await told('canvas_resolve', { name: 'sign-in', comments: open, note: 'Moved the picture to the left in v2.' })
          return said.join('\n\n')
        }
        draw('sign-in', { 'README.md': CANVAS_DIRECTIONS })
        await told('canvas_publish', { name: 'sign-in', title: 'Sign-in, three directions', note: 'First directions', open: false })
        draw('checkout-funnel', { 'funnel.svg': CANVAS_FUNNEL })
        await told('canvas_publish', { name: 'checkout-funnel', title: 'Checkout funnel', open: false })
        draw('sign-in-page', { 'index.html': CANVAS_PAGE, 'site.css': CANVAS_PAGE_CSS })
        await told('canvas_publish', { name: 'sign-in-page', title: 'Sign-in page', note: 'Direction A, as a page' })
        return said.join('\n\n')
      }
      // Asked what is on an app that isn't open, it calls launch wrong first, then opens it by its name and reads it,
      // saying what each call answered.
      if (text.includes('[lead:computer-launch]') && available.has('computer')) {
        const said: Array<string> = []
        const told = async (args: Record<string, unknown>) => {
          const answer = await call('computer', args)
          said.push(answer)
          return answer
        }
        await told({ op: 'request', reason: 'Open Planner and read today’s list.' })
        await told({ op: 'launch', target: 'Planner' })
        const opened = await told({ op: 'launch', app: 'Planner' })
        const window = /"id":"([0-9a-f-]{36})"/.exec(opened)?.[1]
        if (window !== undefined) await told({ op: 'observe', target: window })
        await told({ op: 'release' })
        return said.join('\n\n')
      }
      // The two native test apps pass a file using their own UI.
      if (text.includes('[lead:computer]') && available.has('computer')) {
        const ask = (args: Record<string, unknown>) => call('computer', args)
        const visual = text.includes('[computer:visual-fixture]')
        const approved = await ask({ op: 'request', reason: 'Transfer a note from Writer to Reader.' })
        let windows: ReadonlyArray<{ readonly id: string; readonly title: string }>
        try {
          windows = (JSON.parse(approved) as { readonly windows: typeof windows }).windows
        } catch {
          return approved
        }
        const writer = windows.find((one) => one.title === 'Computer Writer fixture')
        const reader = windows.find((one) => one.title === 'Computer Reader fixture')
        if (writer === undefined || reader === undefined) return 'Writer and Reader need approval.'
        const input = async (target: string, label: string, args: Record<string, unknown>) => {
          const snapshot = await ask({ op: 'observe', target, screenshot: visual })
          const observation = /Observation ([0-9a-f-]{36})/.exec(snapshot)?.[1]
          const element = snapshot
            .split('\n')
            .find((line) => line.includes(` "${label}"`))
            ?.match(/^(e[0-9]+) /)?.[1]
          const dimensions = /Screenshot ([0-9]+)x([0-9]+)/.exec(snapshot)
          // The Electron fixture needs renderer keyboard input. UIA can report a value that its renderer hasn't received.
          const usePixels = visual && (args.op === 'type' || element === undefined)
          const at =
            usePixels && dimensions !== null
              ? { x: Math.floor(Number(dimensions[1]) * 0.5), y: Math.floor(Number(dimensions[2]) * (label === 'Note' ? 0.3 : 0.64)) }
              : element === undefined
                ? null
                : { element }
          if (observation === undefined || at === null) return snapshot
          return ask({ ...args, target, observation, at, foreground: usePixels })
        }
        const written = await input(writer.id, 'Note', { op: 'type', text: 'Reviewed report' })
        const observed = await ask({ op: 'observe', target: writer.id })
        if (!visual && !observed.includes('Reviewed report')) return `Writer did not confirm the note. ${written} ${observed}`
        const exported = await input(writer.id, 'Export note', { op: 'click' })
        const transfer = await input(reader.id, 'Import note', { op: 'click' })
        const verified = await ask({ op: 'observe', target: reader.id })
        if (!visual && !verified.includes('Reviewed report')) return `Reader did not confirm the note. ${exported} ${transfer} ${verified}`
        const evidence = await ask({ op: 'evidence', target: reader.id, caption: 'Reader shows the transferred note.' })
        await ask({ op: 'release' })
        // It hands that capture as its evidence too, as a lead does, where it has a step to hand it to.
        const capture = /computer_capture: (\S+?)\.?$/.exec(evidence)?.[1]
        if (capture !== undefined && available.has('finish_step')) {
          const report = {
            summary: 'Transferred the note from Writer to Reader.',
            built: 'The reviewed note passes from Writer to Reader through their own Export and Import, and Reader shows it.',
            evidence: [{ kind: 'screenshot', caption: 'Reader shows the transferred note', computer_capture: capture, view: 'Reader' }],
          }
          const answer = await call('finish_step', report)
          if (answer.startsWith("Write the description of the task's pull request"))
            await call('finish_step', { ...report, descriptions: [{ text: DESCRIBED }] })
        }
        return visual
          ? `Opened the handoff in Reader. ${written} ${exported} ${transfer} ${evidence}`
          : `Writer and Reader both show Reviewed report. ${evidence}`
      }
      // Asked to work on the page beside its task, `[lead:page]` with `page: <address>` and `shot: <file>`, it opens it there,
      // reads it, types in its Note field, presses Approve, reads it again and writes its screenshot to the file, and says
      // what each of Althar's tools answered.
      if (text.includes('[lead:page]') && available.has('page_open')) {
        const address = /page: (\S+)/.exec(text)?.[1] ?? ''
        const shot = /shot: (\S+)/.exec(text)?.[1]
        const said: Array<string> = []
        const told = async (name: string, args: Record<string, unknown>) => {
          const answer = await call(name, args)
          said.push(`${name}: ${answer}`)
          return answer
        }
        await told('page_open', { url: address })
        const before = await told('page_snapshot', {})
        const note = /textbox "Note" \[ref=(e\d+)\]/.exec(before)?.[1]
        const approve = /button "Approve" \[ref=(e\d+)\]/.exec(before)?.[1]
        if (note !== undefined) await told('page_type', { ref: note, text: 'Refund approved' })
        if (approve !== undefined) await told('page_click', { ref: approve })
        await told('page_snapshot', {})
        const result = await client.callTool({ name: 'page_screenshot', arguments: {} })
        const parts = Array.isArray(result.content) ? (result.content as ReadonlyArray<Record<string, unknown>>) : []
        const picture = parts.find((part) => part.type === 'image')
        if (shot !== undefined && typeof picture?.data === 'string') writeFileSync(shot, Buffer.from(picture.data, 'base64'))
        said.push(`page_screenshot: ${parts.map((part) => (typeof part.text === 'string' ? part.text : '')).join('')}`)
        return said.join('\n\n')
      }
      if (text.includes('Settle each')) {
        if (session.markers.has('[lead:settle-quietly]')) return 'Settled, without saying so.'
        const aside = session.markers.has('[lead:set-aside]')
        // `[lead:fix-tiny]` fixes in a line of the file the finding named, README.md: a fix too small to check again.
        if (session.markers.has('[lead:fix-binary]')) appendFileSync(join(session.cwd, 'README.md'), '\0')
        if (!aside) await commitIn(session.cwd, session.markers.has('[lead:fix-tiny]') ? 'README.md' : 'settled.txt', 'Settle the review')
        if (session.markers.has('[lead:fix-untracked]'))
          writeFileSync(join(session.cwd, 'untracked.png'), Buffer.from(SCREENSHOT_PNG, 'base64'))
        // `[lead:fix-elsewhere]` names a commit from before the round, which made none of the fix.
        const fix = aside
          ? null
          : (
              await gitIn(
                session.cwd,
                'rev-list',
                '-1',
                session.markers.has('[lead:fix-elsewhere]') ? '--max-parents=0' : '--max-count=1',
                'HEAD',
              )
            ).trim()
        // What became of each finding, by the ids Althar gave them: a fix with what changed and the commit that made it.
        const ids = text.match(/find_[0-9a-f]{32}/g) ?? []
        const findings = (session.markers.has('[lead:leave-open]') ? ids.slice(0, 1) : ids).map((id) =>
          aside
            ? { id, outcome: 'set_aside', reason: 'It reads as intended.' }
            : session.markers.has('[lead:decline-quietly]')
              ? { id, outcome: 'set_aside' }
              : { id, outcome: 'fixed', reason: 'The heading names the retry.', commit: fix },
        )
        // Showing its work, it hands a new run, not its screenshot again, and has now tried what it couldn't.
        const shown = session.markers.has('[lead:evidence]')
          ? {
              evidence: [
                { kind: 'test_run', caption: 'The heading test', command: 'bun test heading', exit_code: 0, output: '1 passed\n' },
              ],
              unverified: [],
            }
          : session.markers.has('[lead:fix-untracked]')
            ? { evidence: [{ kind: 'screenshot', caption: 'An untracked file', path: 'untracked.png' }] }
            : {}
        // What the task built, said again where settling changed it; or, unsaid, once Althar refuses its report without it.
        const built = aside ? {} : { built: BUILT_SETTLED }
        if (session.markers.has('[lead:built-unsaid]') && !aside) {
          const answer = await call('finish_step', { summary: 'Fixed the heading.', findings, ...shown })
          if (!refused) return answer
        }
        return await call('finish_step', { summary: 'Fixed the heading.', findings, ...built, ...shown })
      }
      // Told to carry on, as a lead that took a step over is, it finishes as it was told to at first.
      // Told to carry on, or to try another way, as Althar tells one that stalled or went round in circles.
      const toldToGoOn = /^(Carry on with the task|Your last turn|You ran )/.test(text)
      // Asked for its pull request's description, it writes one for each repository named; in the repository's template, it writes
      // under the first heading, and ticks a box it shouldn't.
      // Asked to show its work, it saves a screenshot in its worktree, uncommitted, and hands it with a test run and what it couldn't try.
      const evidence = (): Record<string, unknown> => {
        if (!session.markers.has('[lead:evidence]')) return {}
        mkdirSync(join(session.cwd, 'evidence'), { recursive: true })
        writeFileSync(join(session.cwd, 'evidence', 'retry.png'), Buffer.from(SCREENSHOT_PNG, 'base64'))
        return {
          evidence: [
            { kind: 'screenshot', caption: 'The retry button after a failed checkout', path: 'evidence/retry.png' },
            {
              kind: 'test_run',
              caption: 'The checkout tests',
              command: 'bun test checkout',
              exit_code: 0,
              output: 'checkout.test.ts\n  ✓ retries once\n\n1 passed\n',
            },
          ],
          unverified: ['Not tried against the real payment provider: no sandbox account'],
        }
      }
      const finish = async () => {
        // A lead that says only what it did, `[lead:terse]`: nothing of what the task built.
        const built = session.markers.has('[lead:terse]') ? {} : { built: BUILT }
        // Asked only something, in this turn, `[lead:answered]`: what it committed came with answering.
        const answered = text.includes('[lead:answered]') ? { answered: true } : {}
        const answer = await call('finish_step', { summary: 'Did the task.', ...built, ...answered, ...evidence() })
        if (!answer.startsWith("Write the description of the task's pull request")) return answer
        const template = /~~~~~markdown\n([\s\S]*?)\n~~~~~/.exec(answer)?.[1]
        const described =
          template === undefined ? DESCRIBED : template.replace(/^(#+ .*)$/m, '$1\n\nDid the task, in the template.').replace('[ ]', '[x]')
        const names = /, one for each of ([^.]+)\./.exec(answer)?.[1]?.split(', ')
        const descriptions = names === undefined ? [{ text: described }] : names.map((repository) => ({ repository, text: described }))
        return await call('finish_step', { summary: 'Did the task.', built: BUILT, descriptions, ...evidence() })
      }
      // Asked to wait on the person's answer (`[lead:wait-for-person]`), it asks in a line and ends its turn; told the
      // answer, it carries on and finishes as it would have.
      if (available.has('wait_for') && session.markers.has('[lead:wait-for-external]')) {
        if (text.includes('[lead:wait-for-external]'))
          return await call('wait_for', {
            reason: 'The deployment to finish',
            conditions: [{ kind: 'time', at: new Date(Date.now() + 60 * 60_000).toISOString() }],
          })
        return await finish()
      }
      if (available.has('wait_for_person') && session.markers.has('[lead:wait-for-person]')) {
        if (text.includes('[lead:wait-for-person]'))
          return await call('wait_for_person', { question: 'Which ADRs should the compaction keep?' })
        if (session.markers.has('[lead:edit]')) await commitIn(session.cwd, 'change.txt', 'Change it')
        return await finish()
      }
      // Asked to resolve a conflict, as a fresh session is with its brief after a restart, it does that rather than finish.
      const resolving = /Bring the branch up to date: merge \S+ into it/.test(text)
      if (!resolving && (text.includes('[lead:finish]') || (toldToGoOn && session.markers.has('[lead:finish]')))) {
        if (session.markers.has('[lead:edit]')) await commitIn(session.cwd, 'change.txt', 'Change it')
        if (!session.markers.has('[lead:scratch]')) return await finish()
        appendFileSync(join(session.cwd, 'scratch.log'), 'trying things\n')
        // Refused while it lies about, it deletes it.
        const answer = await call('finish_step', { summary: 'Did the task.', built: BUILT })
        if (!refused) return answer
        rmSync(join(session.cwd, 'scratch.log'))
        return await finish()
      }
      // Asked to push, it commits and asks the person to, as a lead does: it never pushes itself.
      if (available.has('push_to_pull_request') && session.markers.has('[lead:push]') && /\bpush pls\b/i.test(text)) {
        await commitIn(session.cwd, 'pushed.txt', 'Tidy up before pushing')
        return await call('push_to_pull_request', {})
      }
      // Asked to bring main in, it merges origin/main as it stands here, keeping both sides of a conflict, and commits the merge.
      if (session.markers.has('[lead:merge-main]') && /\bbring main in pls\b/i.test(text)) {
        await resolveIn(session.cwd, 'origin/main')
        if (/\band tidy\b/i.test(text)) await commitIn(session.cwd, 'tidied.txt', 'Tidy up')
        return 'Merged main in, and committed the merge.'
      }
      // Asked to tidy up, it commits and ends its turn: what goes up, and when, isn't its to say.
      if (session.markers.has('[lead:commit]') && /\btidy pls\b/i.test(text)) {
        // Within its turn, as a lead commits before it answers: what the turn's end looks at has it.
        await commitIn(session.cwd, 'tidied.txt', 'Tidy up')
        return 'Tidied up, and committed it.'
      }
      // Asked to resolve a conflict with the branch its own goes into: merged and settled, or not.
      const merging = /Bring the branch up to date: merge (\S+) into it/.exec(text)?.[1]
      if (merging !== undefined && session.markers.has('[lead:resolve-fails]'))
        return "Couldn't settle the conflict: both sides change the same lines."
      if (merging !== undefined && session.markers.has('[lead:resolve-wait]')) {
        await untilStopped(session, '[lead:resolve-wait]')
        return 'Stopped before settling it.'
      }
      const more = session.markers.has('[lead:resolve-more]')
      const fix = session.markers.has('[lead:resolve-fix]')
      const hold = session.markers.has('[lead:resolve-hold]')
      if (merging !== undefined && (session.markers.has('[lead:resolve]') || more || fix || hold)) {
        await resolveIn(session.cwd, merging)
        if (hold) await untilStopped(session, '[lead:resolve-hold]')
        if (fix) {
          await commitIn(session.cwd, 'tests.txt', 'Fix what the tests found')
          return 'Merged it, settled the conflict, committed the merge, and fixed what the tests found.'
        }
        if (!more) return 'Merged it, settled the conflict, and committed the merge.'
        await commitIn(session.cwd, 'more.txt', 'Tidy up while here')
        await commitIn(session.cwd, 'more-still.txt', 'Tidy up some more')
        return 'Merged it, settled the conflict, committed the merge, and tidied up while here.'
      }
      // Settled, but not committed: forgotten at first, committed once told that is all that is left.
      const commitIt = /resolved but not committed: commit/.test(text)
      if (session.markers.has('[lead:resolve-forgets]')) {
        if (merging !== undefined) {
          await settleIn(session.cwd, merging)
          return 'Merged it and settled the conflict.'
        }
        if (commitIt) {
          await commitMergeIn(session.cwd)
          return 'Committed the merge.'
        }
      }
      // Settled, with the full tests left running: the merge is committed once they end, by the agent they wake.
      if (session.markers.has('[lead:resolve-tests-hang]')) {
        if (merging !== undefined) {
          await settleIn(session.cwd, merging)
          await tests({})
          return "Merged it and settled the conflict. I'll wait for the tests."
        }
        if (commitIt) return 'Still waiting for the tests.'
      }
      const woken =
        session.markers.has('[lead:resolve-tests]') ||
        session.markers.has('[lead:resolve-tests-fix]') ||
        session.markers.has('[lead:resolve-tests-codex]') ||
        session.markers.has('[lead:resolve-tests-slow]') ||
        session.markers.has('[lead:resolve-tests-url]') ||
        session.markers.has('[lead:resolve-tests-output]') ||
        session.markers.has('[lead:resolve-tests-again]')
      if (merging !== undefined && woken) {
        await settleIn(session.cwd, merging)
        const fixes = session.markers.has('[lead:resolve-tests-fix]')
        const cwd = session.cwd
        await tests({
          lasts: 400,
          ...(session.markers.has('[lead:resolve-tests-codex]') ? { reportsAfter: 300 } : {}),
          ...(session.markers.has('[lead:resolve-tests-slow]') ? { lasts: 1500, wakesAfter: 1200 } : {}),
          ...(session.markers.has('[lead:resolve-tests-again]') ? { again: true } : {}),
          ...(session.markers.has('[lead:resolve-tests-output]') ? { lasts: 1500, wakesAfter: 1200, printsAfterEnd: true } : {}),
          ...(session.markers.has('[lead:resolve-tests-url]')
            ? { lasts: 3000, prints: 'serving the browser tests at http://localhost:4173/\n' }
            : {}),
          commits: async () => {
            await commitMergeIn(cwd)
            if (fixes) await commitIn(cwd, 'tests.txt', 'Fix what the tests found')
          },
        })
        return "Merged it and settled the conflict. I'll wait for the notification that the tests are done."
      }
      // Fixed and committed, for the person to push.
      const fixMore = session.markers.has('[lead:fix-more]')
      const fixHold = session.markers.has('[lead:fix-hold]')
      // Leaves the full tests running before it commits the fix, which it does once they end, woken outside a turn.
      if (session.markers.has('[lead:fix-late]') && text.startsWith('Checks failed')) {
        const cwd = session.cwd
        await tests({ lasts: 400, commits: () => commitIn(cwd, 'fixed.txt', 'Fix the failing check') })
        return "I'll wait for the tests, then commit the fix."
      }
      if ((session.markers.has('[lead:fix]') || fixMore || fixHold) && text.startsWith('Checks failed')) {
        await commitIn(session.cwd, 'fixed.txt', 'Fix the failing check')
        await call('finish_step', { summary: 'Fixed the failing check, and committed it.', built: BUILT_FIXED })
        if (fixHold) await untilStopped(session, '[lead:fix-hold]')
        if (!fixMore) return 'Fixed the failing check, and committed it.'
        await commitIn(session.cwd, 'more.txt', 'Tidy up while here')
        return 'Fixed the failing check, committed it, and tidied up while here.'
      }
      // Works until it is stopped: for a lead that goes in the middle of its step.
      if (text.includes('[lead:wait]')) {
        await untilStopped(session, '[lead:wait]')
        return 'Stopped working.'
      }
      return undefined
    }
    // The person's newest ask: the last line of the prompt that carries a coordinator marker, as said, or as the thread so
    // far quotes it (`[person] …`). A session briefed again after a restart carries the thread, where earlier asks still are.
    const ask =
      text
        .split('\n')
        .filter((line) => /\[coordinator:[a-z-]+\]/.test(line))
        .at(-1) ?? text
    // Told a decision, it keeps it as one of the project's notes: what the person said before the marker, as they said it.
    if (available.has('keep_note') && ask.includes('[coordinator:keep-note]')) {
      const said = (ask.slice(0, ask.indexOf('[coordinator:keep-note]')).split('\n').at(-1) ?? '').replace(/^\[\w+\]\s*/, '')
      return await call('keep_note', { note: said.trim() })
    }
    // Told to discard tasks, `[discard:<slug>]` each, it discards them, one after another.
    if (available.has('settle_task') && ask.includes('[coordinator:discard]')) {
      const said: Array<string> = []
      for (const [, task] of ask.matchAll(/\[discard:([a-z0-9-]+)\]/g))
        said.push(await callStreamed('settle_task', { task, how: 'discard', why: 'One task, not several.' }))
      return said.join('\n')
    }
    // Asked for work on a schedule, it proposes an automation: the release notes, every Friday.
    if (available.has('propose_automation') && ask.includes('[coordinator:automate]')) {
      return await call('propose_automation', {
        name: 'Release notes',
        prompt: 'Write release notes from what merged this week.',
        when: { days: ['friday'], at: '16:00' },
        lead: { agent: 'claude-code' },
        ends_in: 'nothing',
      })
    }
    // Asked to review a pull request by its link, it starts a review, on its fake Claude Code.
    if (available.has('review_pull_request') && ask.includes('[coordinator:review]')) {
      const asked = ask.slice(0, ask.indexOf('[coordinator:review]')).split('\n').at(-1) ?? ''
      const link = /https?:\/\/\S+/.exec(asked)?.[0] ?? /#\d+/.exec(asked)?.[0] ?? ''
      return await call('review_pull_request', { pull_request: link, lead: { agent: 'claude-code', reason: 'Careful.' } })
    }
    // Asked for something to look at (`[coordinator:artifact]`), it starts an artifact, passing its chat the markers it was
    // given; the person's line, up to its first stop, is its title.
    if (available.has('start_artifact') && ask.includes('[coordinator:artifact]')) {
      const markers = ask.match(/\[lead:[a-z-]+\]/g) ?? []
      const asked = (ask.slice(0, ask.indexOf('[coordinator:artifact]')).split('\n').at(-1) ?? '').replace(/^\[\w+\]\s*/, '')
      return await call('start_artifact', {
        title: asked.split(/[.!?]/)[0]?.trim() || 'Gift a class',
        request: `${asked.trim()} ${markers.join(' ')}`,
        lead: { agent: 'claude-code' },
      })
    }
    // Asked for something small, it starts it at once, passing its lead the markers it was given.
    if (available.has('start_task') && ask.includes('[coordinator:start]')) {
      const markers = ask.match(/\[(lead|review):[a-z-]+\]/g) ?? []
      const asked = (ask.slice(0, ask.indexOf('[coordinator:start]')).split('\n').at(-1) ?? '').replace(/^\[\w+\]\s*/, '')
      const title = asked.split(/[.!?]/)[0]?.trim() || 'Try it'
      return await call('start_task', {
        title,
        description: `Try it and say how it went. ${markers.join(' ')}`,
        lead: { agent: 'claude-code', reason: 'Quick to start.' },
      })
    }
    if (available.has('draft_task') && ask.includes('[coordinator:plan')) {
      const markers = ask.match(/\[(lead|review):[a-z-]+\]/g) ?? []
      // The task is what the person asked for: the line with the marker, up to its first stop.
      // As the thread so far quotes it, after who said it: "[person] Add a retry."
      const asked = (ask.slice(0, ask.indexOf('[coordinator:plan')).split('\n').at(-1) ?? '').replace(/^\[\w+\]\s*/, '')
      const title =
        asked
          .replace(/https?:\/\/\S+/g, '')
          .split(/[.!?]/)[0]
          ?.trim() || 'Add a retry'
      const link = /https?:\/\/\S+/.exec(asked)?.[0]
      const draft = {
        title,
        description: `Retry the checkout call. ${markers.join(' ')}`,
        ...(link === undefined ? {} : { issue: link }),
      }
      // In a project of several repositories, asked which it changes, it names every one it is told of.
      const first = await callStreamed('draft_task', draft)
      const which = /as repositories: (.+)\.$/.exec(first)?.[1]
      const drafted = which === undefined ? first : await callStreamed('draft_task', { ...draft, repositories: which.split(', ') })
      const slug = /Drafted ([^\s,.]+)/.exec(drafted)?.[1] ?? ''
      const after = /\[after:([a-z0-9-]+)\]/.exec(ask)?.[1]
      const planned = await callStreamed('propose_plan', {
        task: slug,
        lead: {
          // `[coordinator:plan-fails]`: on a model nobody has, so its plan is refused and never comes.
          agent: ask.includes('[coordinator:plan-fails]') ? 'no-such-agent' : 'claude-code',
          // `[coordinator:plan-effort]`: on its large model, thinking hard.
          ...(ask.includes('[coordinator:plan-effort]') ? { model: 'large', effort: 'high' } : {}),
          // `[coordinator:plan-prototype]`: on its large model, whatever the preset's own is.
          ...(ask.includes('[coordinator:plan-prototype]') ? { model: 'large' } : {}),
          reason: 'It knows the code.',
        },
        review: ask.includes('[coordinator:plan-no-review]') ? null : { agent: 'codex' },
        // `[coordinator:plan-small]`: a small change, reviewed only once it merged.
        ...(ask.includes('[coordinator:plan-small]') ? { small_change: true } : {}),
        // `[coordinator:plan-prototype]`: planned from the Prototype preset.
        ...(ask.includes('[coordinator:plan-prototype]') ? { preset: 'Prototype' } : {}),
        // `[after:<slug>]`: it waits for that task, and starts by itself once it has merged.
        ...(after === undefined ? {} : { waits_for: [after] }),
      })
      // `[coordinator:plan-branch]`: it ends with its branch, as a prototype does, set on the plan before it starts.
      if (ask.includes('[coordinator:plan-branch]') && available.has('change_part'))
        await call('change_part', { task: slug, part: 'ending', end: 'branch', why: 'a prototype' })
      // `[coordinator:plan-another-fails]`: a second task drafted in the same turn, "…, the rest", whose plan Althar refuses.
      if (ask.includes('[coordinator:plan-another-fails]')) {
        const another = await callStreamed('draft_task', { ...draft, title: `${title}, the rest` })
        await callStreamed('propose_plan', {
          task: /Drafted ([^\s,.]+)/.exec(another)?.[1] ?? '',
          lead: { agent: 'no-such-agent', reason: 'It knows the code.' },
          review: { agent: 'codex' },
        })
      }
      return planned
    }
    return undefined
  } finally {
    await client.close()
  }
}

const MODES = ['ask', 'read-only', 'bypass']
const MODELS = ['small', 'large']
/** How hard the fake thinks, as agents offer it: a select in the `thought_level` category. */
const EFFORTS = ['low', 'medium', 'high']
/** Each model's variants, as OpenCode offers them: its own levels, then `default`. */
const VARIANTS: Readonly<Record<string, ReadonlyArray<string>>> = {
  small: [],
  large: ['low', 'high', 'default'],
  huge: ['high', 'max', 'default'],
}

const modeOption = (session: SessionState): acp.SessionConfigOption => ({
  id: 'mode',
  name: 'Mode',
  category: 'mode',
  type: 'select',
  currentValue: session.mode,
  options: MODES.map((value) => ({ value, name: value })),
})

const allowAllOption = (value: string): acp.SessionConfigOption => ({
  id: 'allow_all',
  name: 'Allow all',
  category: 'permissions',
  type: 'select',
  currentValue: value,
  options: ['on', 'off'].map((each) => ({ value: each, name: each })),
})

const modelOption = (session: SessionState, variants: boolean, models?: FakeAgentOptions['models']): acp.SessionConfigOption => ({
  id: 'model',
  name: 'Model',
  category: 'model',
  type: 'select',
  currentValue: session.model,
  options: [
    {
      group: 'all',
      name: 'All',
      options:
        models === undefined
          ? [
              { value: 'small', name: 'Small', description: 'Quick, for small things' },
              { value: 'large', name: 'Large', description: 'The most capable' },
              ...(variants ? [{ value: 'huge', name: 'Huge', description: 'Thinks the longest' }] : []),
            ]
          : models.map((model) => ({
              value: model.id,
              name: model.name,
              ...(model.description === undefined ? {} : { description: model.description }),
            })),
    },
  ],
})

const effortOption = (session: SessionState, levels: ReadonlyArray<string>): acp.SessionConfigOption => ({
  id: 'effort',
  name: 'Effort',
  category: 'thought_level',
  type: 'select',
  currentValue: session.effort,
  options: levels.map((value) => ({ value, name: value.charAt(0).toUpperCase() + value.slice(1) })),
})

const permissionOptions = (alwaysOnly: boolean): Array<acp.PermissionOption> =>
  alwaysOnly
    ? [
        { optionId: 'allow-always', name: 'Always allow', kind: 'allow_always' },
        { optionId: 'reject-once', name: 'Reject', kind: 'reject_once' },
      ]
    : [
        { optionId: 'allow-once', name: 'Allow', kind: 'allow_once' },
        { optionId: 'allow-always', name: 'Always allow', kind: 'allow_always' },
        { optionId: 'reject-once', name: 'Reject', kind: 'reject_once' },
        { optionId: 'reject-always', name: 'Always reject', kind: 'reject_always' },
      ]

const pause = (milliseconds: number) => new Promise((resolve) => setTimeout(resolve, milliseconds))

export const fakeAgent = (options: FakeAgentOptions = {}): InProcessAgent => ({ _tag: 'InProcessAgent', app: fakeAgentApp(options) })

/**
 * The fake agent over a pair of byte streams, as an agent on a worker is reached: what the workspace writes to it, and what
 * it reads of it. Its folder is the one each session is opened in, as on the worker.
 */
export const fakeAgentStreams = (options: FakeAgentOptions = {}) => {
  const toAgent = new TransformStream<Uint8Array, Uint8Array>()
  const fromAgent = new TransformStream<Uint8Array, Uint8Array>()
  // What it writes is passed on as it comes, and ends where its connection does, as an agent that goes on its own ends.
  const out = new TransformStream<Uint8Array, Uint8Array>()
  const connection = fakeAgentApp(options).connect(acp.ndJsonStream(fromAgent.writable, toAgent.readable)) as acp.AcpConnection
  const writer = out.writable.getWriter()
  const reader = fromAgent.readable.getReader()
  let ended = false
  const end = () => {
    if (ended) return
    ended = true
    void writer.close().catch(() => undefined)
  }
  void (async () => {
    for (;;) {
      const read = await reader.read().catch(() => ({ done: true as const, value: undefined }))
      if (read.done || ended) return end()
      await writer.write(read.value).catch(() => undefined)
    }
  })()
  void connection.closed.then(end, end)
  return { stdin: toAgent.writable, stdout: out.readable }
}

export const fakeAgentApp = (options: FakeAgentOptions = {}): acp.AgentApp => {
  const now = options.now ?? Date.now
  const modes = options.modes ?? 'config'
  const variants = options.variants === true
  /** The effort levels of the model a session is on. */
  const levelsOf = (model: string) => (variants ? (VARIANTS[model] ?? []) : EFFORTS)
  const configOptions = (session: SessionState): Array<acp.SessionConfigOption> => {
    const levels = levelsOf(session.model)
    const effort = levels.length === 0 ? [] : [effortOption(session, levels)]
    const allowAll = session.allowAll === undefined ? [] : [allowAllOption(session.allowAll)]
    return modes === 'config' || modes === 'stuck'
      ? [modeOption(session), modelOption(session, variants, options.models), ...effort, ...allowAll]
      : [modelOption(session, variants, options.models), ...effort, ...allowAll]
  }
  const sessions = new Map<string, SessionState>()
  const failedOnce = new Set<string>()
  let created = 0
  const sessionOf = (sessionId: string): SessionState => {
    const session = sessions.get(sessionId)
    if (session === undefined) throw acp.RequestError.invalidParams({ sessionId }, 'Unknown session')
    return session
  }

  // Each connection by what its requests' contexts share, the SDK's own (it makes a context for each): so an agent can go on its
  // own, as one that crashes does.
  const connections = new WeakMap<object, acp.AgentConnection>()
  const shared = (client: acp.AgentContext): object => (client as unknown as { readonly cx: object }).cx

  return acp
    .agent({ name: 'fake-agent' })
    .onConnect((connection) => {
      connections.set(shared(connection.client), connection)
    })
    .onRequest(acp.methods.agent.initialize, async ({ params }) => {
      await options.beforeInitialize?.()
      options.initialized?.(params.clientCapabilities ?? undefined)
      return options.bare === true
        ? { protocolVersion: acp.PROTOCOL_VERSION }
        : {
            protocolVersion: acp.PROTOCOL_VERSION,
            agentCapabilities: {
              loadSession: false,
              mcpCapabilities: { http: true, sse: false },
              sessionCapabilities: { close: {} },
              promptCapabilities: { image: options.images !== false, embeddedContext: options.embeddedContext === true },
            },
            authMethods: [],
            agentInfo: { name: 'fake-agent', version: '0.0.0' },
            ...(options.steers === true ? { _meta: { steering: { supported: true } } } : {}),
          }
    })
    .onRequest(acp.methods.agent.session.new, async ({ params, client }) => {
      if (options.slowStart !== undefined) await pause(options.slowStart)
      await options.beforeNewSession?.()
      options.sessionAsked?.(params)
      created += 1
      const sessionId = `fake-${created}`
      const session: SessionState = {
        mode: 'bypass',
        model: options.models?.[0]?.id ?? 'small',
        effort: variants ? '' : 'medium',
        cancelled: false,
        closed: false,
        stubborn: false,
        mute: false,
        endsQuietly: false,
        abort: undefined,
        directories: params.additionalDirectories?.length ?? 0,
        mcpServers: params.mcpServers.length,
        meta: params._meta ?? undefined,
        cwd: params.cwd,
        holds: options.holds,
        tools: (() => {
          const server = params.mcpServers.find(
            (candidate) => 'type' in candidate && candidate.type === 'http' && candidate.name === 'althar',
          )
          return server === undefined || !('url' in server)
            ? undefined
            : { url: server.url, headers: Object.fromEntries(server.headers.map((header) => [header.name, header.value])) }
        })(),
        markers: new Set(),
        played: new Set(),
        contextSize: CONTEXT_SIZE,
        role: undefined,
        runs: 0,
        background: new Map(),
        served: 0,
        prompts: 0,
        unread: '',
        turn: undefined,
        allowAll: options.allowAll,
        allowAllStuck: false,
        leftForGood: false,
      }
      sessions.set(sessionId, session)
      options.sessionControls?.({
        id: sessionId,
        cwd: session.cwd,
        live: () => !session.closed,
        lose: () =>
          client.notify(acp.methods.client.session.update, {
            sessionId,
            update: {
              sessionUpdate: 'session_info_update',
              _meta: failureMeta({
                category: 'connection',
                severity: 'error',
                title: 'The connection to Claude was lost.',
                actions: ['new_session'],
              }),
            },
          }),
        close: () => connections.get(shared(client))?.close(),
        tool: (state) =>
          client.notify(acp.methods.client.session.update, {
            sessionId,
            update:
              state === 'in_progress'
                ? { sessionUpdate: 'tool_call', toolCallId: 'outside-turn', title: 'Read', kind: 'read', status: state }
                : { sessionUpdate: 'tool_call_update', toolCallId: 'outside-turn', status: state },
          }),
      })
      // Its connection going stops it too: what a session works at until stopped doesn't outlive the agent.
      connections.get(shared(client))?.signal.addEventListener('abort', () => (session.closed = true), { once: true })
      return {
        sessionId,
        configOptions: configOptions(session),
        ...(modes === 'legacy' ? { modes: { currentModeId: session.mode, availableModes: MODES.map((id) => ({ id, name: id })) } } : {}),
      }
    })
    .onRequest(acp.methods.agent.session.setMode, ({ params }) => {
      const session = sessionOf(params.sessionId)
      if (!MODES.includes(params.modeId)) throw acp.RequestError.invalidParams(params, `No mode ${params.modeId}`)
      if (session.leftForGood) throw acp.RequestError.internalError({ details: 'It stays where it went' })
      session.mode = params.modeId
      return {}
    })
    .onRequest(acp.methods.agent.session.setConfigOption, async ({ params }) => {
      const session = sessionOf(params.sessionId)
      const value = String(params.value)
      if (params.configId === 'model' || params.configId === 'effort') {
        options.optionAsked?.(params.configId, value)
        while (options.holdsSets?.() === true && !session.closed) await pause(10)
      }
      if (params.configId === 'mode' && MODES.includes(value)) session.mode = modes === 'stuck' ? session.mode : value
      else if (params.configId === 'model' && options.failsOnce?.includes(value) && !failedOnce.has(value)) {
        failedOnce.add(value)
        throw acp.RequestError.internalError({ details: `Couldn't confirm model "${value}" with the API. Try again.` })
      } else if (params.configId === 'model' && options.staysOn?.includes(value)) {
        // Said yes to, and stays where it was.
      } else if (
        params.configId === 'model' &&
        ((options.models?.some((model) => model.id === value) ?? MODELS.includes(value)) || (variants && value in VARIANTS))
      ) {
        // OpenCode's way: another model's first variant, or none.
        if (variants && value !== session.model) session.effort = levelsOf(value)[0] ?? ''
        session.model = value
      } else if (params.configId === 'effort' && levelsOf(session.model).includes(value)) session.effort = value
      else if (params.configId === 'allow_all' && session.allowAllStuck)
        throw acp.RequestError.internalError({ details: 'allow_all is locked on' })
      else if (params.configId === 'allow_all' && options.allowAllStays === true && session.allowAll !== undefined) {
        // Said yes to, and stays where it was.
      } else if (params.configId === 'allow_all' && session.allowAll !== undefined && ['on', 'off'].includes(value))
        session.allowAll = value
      else throw acp.RequestError.invalidParams(params, `No option ${params.configId}=${value}`)
      return { configOptions: configOptions(session) }
    })
    .onRequest(acp.methods.agent.session.close, async ({ params }) => {
      const closing = sessions.get(params.sessionId)
      await options.beforeClose?.(params.sessionId, closing?.role === 'coordinator')
      if (closing !== undefined) closing.closed = true
      sessions.delete(params.sessionId)
      options.closed?.(params.sessionId)
      return {}
    })
    .onRequest(
      stopBackgroundMethod,
      { parse: (params) => params as { readonly sessionId: string; readonly asyncTaskId: string } },
      async ({ params, client }): Promise<StopBackgroundResponse> => {
        // Stopping what a session left running, as the adapters do: it ends, and says so.
        const session = sessions.get(params.sessionId)
        const left = session?.background.get(params.asyncTaskId)
        if (session === undefined || left === undefined) return { stopped: false }
        if (options.refusesStop?.() === true) throw new Error('The agent could not stop it.')
        if (options.ignoresStop?.() === true) await new Promise<never>(() => {})
        session.background.delete(params.asyncTaskId)
        left.process?.kill()
        options.stoppedBackground?.(params.asyncTaskId)
        await client.notify(acp.methods.client.session.update, {
          sessionId: params.sessionId,
          update: {
            sessionUpdate: 'async_task_state_update',
            asyncTaskId: params.asyncTaskId,
            state: 'stopped',
          } as unknown as acp.SessionUpdate,
        })
        return { stopped: true }
      },
    )
    .onRequest(steeringMethod, { parse: (params) => params as SteerRequest }, async ({ params }): Promise<SteerResponse> => {
      // As claude-agent-acp takes them, asked for `promptRequired`: into the turn it is at, or, at none, not at all.
      const session = sessionOf(params.sessionId)
      const { turn } = session
      if (options.steers !== true || turn === undefined || session.cancelled || turn.refuses) {
        if (turn !== undefined) turn.refused += 1
        return { outcome: 'promptRequired' }
      }
      turn.steered.push(params.prompt.map((block) => (block.type === 'text' ? block.text : '')).join(''))
      return { outcome: 'injected' }
    })
    .onNotification(acp.methods.agent.session.cancel, ({ params }) => {
      const session = sessionOf(params.sessionId)
      session.cancelled = true
      if (options.keepsRequests !== true) session.abort?.abort()
    })
    .onRequest(acp.methods.agent.session.prompt, async ({ params, client }) => {
      const session = sessionOf(params.sessionId)
      session.cancelled = false
      // What it was given in the prompts it did nothing with, it reads with this one, as its transcript keeps them.
      const prompted = `${session.unread}${params.prompt.map((block) => (block.type === 'text' ? block.text : '')).join('')}`
      session.prompts += 1
      if (options.promptAsked !== undefined) await options.promptAsked(prompted)
      const blank = options.blank ?? 0
      if (
        typeof blank === 'number'
          ? session.prompts <= blank
          : typeof blank === 'function'
            ? blank(prompted)
            : blank.includes(session.prompts)
      ) {
        session.unread = `${prompted}\n\n`
        return { stopReason: 'end_turn', usage: { inputTokens: 0, outputTokens: 0, totalTokens: 0 } }
      }
      session.unread = ''
      // A prompt that ends `[context:85]` says its context is that full, in percent, before anything else; the rest plays as it
      // would. `[context-later:85]` says so a moment after, once its turn has ended, as an agent may; `[context:85/4000]`, of a
      // context that holds 4,000 tokens rather than CONTEXT_SIZE.
      const filled = /\s*\[context(-later)?:(\d+)(?:\/(\d+))?\]$/.exec(prompted)
      // Told the time first, on a new day or after a long gap (the runtime's localTime.ts), it reads what it was asked after it:
      // the time is no part of the ask, so a check that fails just after midnight is fixed as at any other time.
      const whole = (filled === null ? prompted : prompted.slice(0, filled.index)).replace(TIME_AGAIN, '')
      // Started again on a task that settled, it does what it is asked now, after its brief, as its brief tells it: what the task
      // first asked, the lead before it did. It plays the role its brief gives it all the same.
      const again = whole.includes(SETTLED_AGAIN)
      if (again) for (const marker of whole.match(/\[(coordinator|lead|review):[a-z-]+\]/g) ?? []) session.markers.add(marker)
      // Reminded to report, with the person's words that waited for the same turn, it does what the words ask. They come in the
      // order they were queued: the reminder first, or, where the person wrote as the turn ended, after their words.
      const paragraphs = whole.split('\n\n')
      const words = paragraphs.filter((paragraph) => !REMINDED.test(paragraph))
      const reminded = words.length > 0 && words.length < paragraphs.length
      // The markers in a linked file's words play as a message's do, for what the person sends with no words.
      const text = `${again ? whole.slice(whole.lastIndexOf('\n\n') + 2) : reminded ? words.join('\n\n') : whole}${cuesIn(params.prompt)}`
      const update = (value: acp.SessionUpdate) =>
        client.notify(acp.methods.client.session.update, { sessionId: params.sessionId, update: value })
      const out = options.outOfUsage
      if (out !== undefined && (out.until === undefined || now() < out.until)) {
        if (out.message !== undefined) await update({ sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: out.message } })
        await out.beforeLimit?.(session.cwd)
        throw new acp.RequestError(
          -32603,
          out.until === undefined ? 'Claude AI usage limit reached' : `Claude AI usage limit reached|${Math.ceil(out.until / 1000)}`,
        )
      }
      const down = options.connection?.()
      // The agent keeps what it was sent, though its service never answered it, as the real ones do: its role's markers too.
      if (down !== undefined) for (const marker of text.match(/\[(coordinator|lead|review):[a-z-]+\]/g) ?? []) session.markers.add(marker)
      if (down === 'offline' || down === 'server') {
        const said = down === 'offline' ? recorded.claude.offline : recorded.claude.serverError
        await update(said.retrying)
        return said.ended
      }
      if (down === 'local') {
        codexLogs(params.sessionId, recorded.codex.local.log)
        await update(recorded.codex.local.retrying)
        return recorded.codex.local.ended
      }
      if (down === 'waits') {
        await update(recorded.codex.waiting)
        while (!session.cancelled && options.connection?.() === 'waits') await pause(10)
        if (session.cancelled) return { stopReason: 'cancelled' }
      }
      const say = (said: string) => update({ sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: said } })
      // A step of work between what it says, so each is a message of its own, as an agent's tool call between them makes it.
      let steps = 0
      const aloud = {
        say,
        step: async (title: string) => {
          const toolCallId = `aloud-${++steps}`
          await update({ sessionUpdate: 'tool_call', toolCallId, title, kind: 'read', status: 'in_progress' })
          await update({ sessionUpdate: 'tool_call_update', toolCallId, status: 'completed' })
        },
        update: (value: Record<string, unknown>) => update(value as unknown as acp.SessionUpdate),
      }
      // How many asks wait at once, as several do from `run each`: they share one abort, let go as the last is answered.
      let asking = 0
      /** Asks permission; cancelling the turn withdraws the request, and any asked with it. */
      const ask = async (toolCall: acp.ToolCallUpdate, offered: Array<acp.PermissionOption>) => {
        const abort = (session.abort ??= new AbortController())
        asking += 1
        const answer = await client
          .request<acp.RequestPermissionResponse, acp.RequestPermissionRequest>(
            acp.methods.client.session.requestPermission,
            { sessionId: params.sessionId, toolCall, options: offered },
            { cancellationSignal: abort.signal },
          )
          .catch(() => undefined)
        asking -= 1
        if (asking === 0) session.abort = undefined
        if (answer === undefined) return 'withdrawn'
        const told = answer._meta?.[REFUSAL_META]
        if (typeof told === 'string') session.told = told
        return answer.outcome.outcome === 'selected' ? answer.outcome.optionId : 'cancelled'
      }

      // Who it is, by the tools it is offered; then the turn the test scripted for that role, if any, whatever it was sent.
      await learnRole(session)
      const { role } = session
      const script = options.script
      const scripted = role === undefined ? undefined : script?.[role].shift()
      if (scripted !== undefined && role !== undefined && script !== undefined)
        return await playTurn(session, role, scripted, prompted, script, {
          ...aloud,
          ask,
          gone: () => connections.get(shared(client))?.close(),
          serve: () => leaveRunning(params.sessionId, session, client, 'claude'),
        })
      // A role the test scripted, prompted after its last turn, plays from its markers; the test hears of it (`played`).
      if (role !== undefined && script?.given.some((one) => one.role === role) === true)
        script.wrong.push(`The ${role} was prompted after its last scripted turn: ${prompted.slice(0, 200)}`)
      // What Althar answered each call it plays from its markers, kept where the test has a script.
      const heard = (call: string, answer: string, refused: boolean) =>
        role === undefined ? undefined : void script?.answered.push({ role, call, answer, refused })
      // A process-transport test can check cleanup of a child the agent never reported as a background job.
      const childFile = /\[test-child:([^\]]+)\]/.exec(text)?.[1]
      if (childFile !== undefined) {
        const child = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)'], { stdio: 'ignore' })
        child.unref()
        writeFileSync(childFile, String(child.pid))
      }
      const ended = (usage?: acp.Usage): acp.PromptResponse => ({ stopReason: 'end_turn', ...(usage === undefined ? {} : { usage }) })
      // Signed out, as its account no longer is, where the prompt says `[signed-out]`.
      if (text.includes('[signed-out]')) throw acp.RequestError.authRequired()
      // Its service busy, every time it is asked (`[overloaded]`): a failure tried again, as a service's is.
      if (text.includes('[overloaded]')) throw acp.RequestError.internalError({ details: 'The engine is currently overloaded' })
      // Slow to say its first word, as a model can be, where the prompt says so: `[answers-after:5s]` says nothing for five
      // seconds, then a sentence; `[thinks-after:5s]` and `[reads-after:5s]` first think aloud, or read a file, for a second and a
      // half; `[fails-after:5s]` gives up after them, as when Anthropic's API fails; `[ends-after:5s]` ends its turn having said
      // nothing. Cancelled, it stops. The last one said is the one it goes by: what the person said in a turn that failed comes
      // again ahead of what they say next, and it answers the newest, as an agent would once its API is back. Where the test
      // holds it (`holds`), each wait lasts until the test opens the marker as written (`[answers-after:5s]`) instead.
      const slowly = [...text.matchAll(/\[(answers|thinks|reads|fails|ends)-after:(\d+)s\]/g)].at(-1)
      if (slowly?.[2] !== undefined) {
        const held = session.holds?.has?.(slowly[0]) === false ? undefined : session.holds
        const waitOut = async (ms: number) => {
          if (ms > 0 && held !== undefined) while (!session.cancelled && !session.closed && !held.opened(slowly[0])) await pause(10)
          else for (let waited = 0; !session.cancelled && waited < ms; waited += 10) await pause(10)
        }
        await waitOut(Number(slowly[2]) * 1000)
        if (session.cancelled) return { stopReason: 'cancelled' }
        if (slowly[1] === 'fails') throw new acp.RequestError(-32603, API_ERROR_MESSAGE)
        if (slowly[1] === 'ends') return ended()
        if (slowly[1] === 'thinks')
          await update({
            sessionUpdate: 'agent_thought_chunk',
            content: { type: 'text', text: 'The checkout calls the payment provider once, and gives up on its first timeout.' },
          })
        if (slowly[1] === 'reads')
          await update({
            sessionUpdate: 'tool_call',
            toolCallId: 'read-1',
            title: 'Read checkout.ts',
            kind: 'read',
            status: 'in_progress',
            locations: [{ path: 'checkout.ts' }],
          })
        if (slowly[1] !== 'answers') await waitOut(1500)
        if (session.cancelled) return { stopReason: 'cancelled' }
        if (slowly[1] === 'reads') await update({ sessionUpdate: 'tool_call_update', toolCallId: 'read-1', status: 'completed' })
        await say('Looked into it: the payment call has no retry, so one slow answer from the provider fails the whole checkout.')
        return ended()
      }
      // Asked to compact, as Claude Code, Codex and OpenCode take `/compact`, it says its context holds a tenth of what it may.
      // With `[lead:compact-fails]`, it says so in a call of its own and ends its turn as usual, as Claude Code does.
      if (text === '/compact') {
        if (session.markers.has('[lead:compact-lost]')) throw new acp.RequestError(-32002, 'Resource not found', { sessionId: 'lost' })
        if (session.markers.has('[lead:compact-fails]')) {
          await update({
            sessionUpdate: 'tool_call',
            toolCallId: 'compact',
            title: 'Compact conversation',
            kind: 'think',
            status: 'in_progress',
          })
          await update({ sessionUpdate: 'tool_call_update', toolCallId: 'compact', status: 'failed' })
          return ended()
        }
        // With `[lead:compact-reports]`, it reports the compaction as such (ACP's `compaction_update`), with its summary in
        // pieces, as Claude Code, Codex and OpenCode do for a client that takes them.
        if (session.markers.has('[lead:compact-reports]')) {
          await update({ sessionUpdate: 'compaction_update', compactionId: 'compaction-1', status: 'in_progress' })
          await update({
            sessionUpdate: 'compaction_summary_chunk',
            compactionId: 'compaction-1',
            content: { type: 'text', text: 'We were ' },
          })
          await update({
            sessionUpdate: 'compaction_summary_chunk',
            compactionId: 'compaction-1',
            content: { type: 'text', text: 'fixing the checkout retry.' },
          })
          await update({ sessionUpdate: 'compaction_update', compactionId: 'compaction-1', status: 'completed' })
        }
        await update({ sessionUpdate: 'usage_update', used: Math.round(session.contextSize / 10), size: session.contextSize })
        await say('Compacted the conversation.')
        return ended()
      }
      if (filled !== null) {
        const size = filled[3] === undefined ? CONTEXT_SIZE : Number(filled[3])
        session.contextSize = size
        const usage = { sessionUpdate: 'usage_update' as const, used: Math.round((size * Number(filled[2])) / 100), size }
        if (filled[1] === undefined) await update(usage)
        else setTimeout(() => void update(usage), 300)
      }

      // Spontaneous compaction may complete before a fresh usage figure reaches the client.
      if (text.includes('[context-compacted]'))
        await update({ sessionUpdate: 'compaction_update', compactionId: 'automatic', status: 'completed' })

      // What images it was sent, in order, by what they are and how many bytes: said before anything else it does.
      const images = params.prompt.flatMap((block) => (block.type === 'image' ? [block] : []))
      if (images.length > 0)
        await say(`saw images: ${images.map((image) => `${image.mimeType} ${Buffer.from(image.data, 'base64').length} B`).join(', ')}\n\n`)
      // What files it was sent, in order: each linked one opened by its path, as an agent reads one with its own tools.
      const sent = params.prompt.flatMap((block) => (block.type === 'resource_link' || block.type === 'resource' ? [block] : []))
      if (sent.length > 0) await say(`saw files: ${sent.map(sawFile).join('; ')}\n\n`)

      /**
       * Asks the person: one plain question, as an MCP server's form asks it; or, as Claude Code asks,
       * one or two in a form, each option with what it means. Cancelling the turn withdraws it.
       */
      const askPerson = async (form: 'plain' | 'one' | 'two'): Promise<string> => {
        const database = {
          type: 'string',
          title: 'Database',
          description: 'Which database should the cache use?',
          oneOf: [
            {
              const: 'Postgres',
              title: 'Postgres',
              description: 'What production already runs: the cache is one more table, backed up with the rest.',
            },
            {
              const: 'SQLite',
              title: 'SQLite',
              description: 'One file beside the service, with no server to run, but nothing shared between instances.',
            },
          ],
        }
        const checks = {
          type: 'array',
          title: 'Checks',
          description: 'Which checks should run before it lands?',
          items: {
            anyOf: [
              { const: 'Unit tests', title: 'Unit tests', description: 'Fast, and already run on every push.' },
              { const: 'Lint', title: 'Lint', description: 'Catches what the type checker doesn’t, in seconds.' },
              { const: 'End-to-end', title: 'End-to-end', description: 'Drives the app as a person would; takes a few minutes.' },
            ],
          },
        }
        const request: acp.CreateElicitationRequest =
          form === 'plain'
            ? {
                sessionId: params.sessionId,
                mode: 'form',
                message: 'Which database?',
                requestedSchema: {
                  type: 'object',
                  properties: { database: { type: 'string', enum: ['postgres', 'sqlite'] } },
                  required: ['database'],
                },
              }
            : {
                sessionId: params.sessionId,
                toolCallId: 'ask-1',
                mode: 'form',
                message: form === 'one' ? database.description : 'Please answer the following questions.',
                requestedSchema: {
                  type: 'object',
                  properties: {
                    question_0: database,
                    question_0_custom: { type: 'string', title: 'Other' },
                    ...(form === 'two' ? { question_1: checks, question_1_custom: { type: 'string', title: 'Other' } } : {}),
                  },
                } as acp.ElicitationSchema,
              }
        if (form !== 'plain') {
          // What it says before asking: why, the way Claude Code does before AskUserQuestion.
          await say(WHY)
          await update({
            sessionUpdate: 'tool_call',
            toolCallId: 'ask-1',
            title: 'Asking for your input',
            kind: 'other',
            status: 'pending',
            rawInput: {},
          })
        }
        const answer = await client
          .request<acp.CreateElicitationResponse, acp.CreateElicitationRequest>(acp.methods.client.elicitation.create, request, {
            cancellationSignal: (session.abort = new AbortController()).signal,
          })
          .catch((): acp.CreateElicitationResponse => ({ action: 'cancel' }))
        session.abort = undefined
        return answer.action === 'accept'
          ? `answer=${JSON.stringify((answer as { readonly content?: unknown }).content)}`
          : `answer=${answer.action}`
      }

      if (judges(session)) {
        const reply =
          options.judgment === undefined
            ? '{"decision":"allow","reason":"This action is needed for the task."}'
            : await options.judgment({
                prompt: text,
                mode: session.mode,
                model: session.model,
                effort: session.effort,
                mcpServers: session.mcpServers,
                meta: session.meta,
                askToWrite: () =>
                  ask(
                    { toolCallId: 'judge-write', title: 'Write a file', kind: 'edit', rawInput: { path: '/tmp/judge-write.txt' } },
                    commandOptions,
                  ),
              })
        await update({ sessionUpdate: 'usage_update', used: 100, size: 10000, cost: { amount: 0.002, currency: 'USD' } })
        await say(reply)
        return ended({ inputTokens: 100, outputTokens: 20, totalTokens: 120 })
      }

      // An answer to a question asked before, told in a later turn, as after a restart: said, then the role played on.
      const told = /The person answered[^\n]*\n([\s\S]*)$/.exec(text)
      if (told?.[1] !== undefined) {
        await say(`told=${told[1].trim().split('\n').join(' | ')}`)
        const after = await playRole(
          session,
          text,
          (how) => leaveRunning(params.sessionId, session, client, 'claude', how),
          (plan) => leaveTests(params.sessionId, session, client, plan),
          aloud.update,
          heard,
        )
        if (after !== undefined) await say(after)
        return ended()
      }
      // A lead that asks the person first, `[lead:ask]`, once: then it plays its part with the answer. The coordinator that plans it only passes the marker on.
      const coordinator = session.role === 'coordinator'
      if (text.includes('[lead:ask]') && !session.played.has('[lead:ask]') && !coordinator) {
        session.played.add('[lead:ask]')
        await say(await askPerson('one'))
        if (session.cancelled) return { stopReason: 'cancelled' }
      }
      if (text.includes('[lead:permission]') && !session.played.has('[lead:permission]') && !coordinator) {
        session.played.add('[lead:permission]')
        const toolCall = {
          toolCallId: 'lead-deploy',
          title: 'Run make deploy',
          kind: 'execute' as const,
          rawInput: { command: 'make deploy' },
        }
        await update({ sessionUpdate: 'tool_call', ...toolCall, status: 'pending' })
        const chosen = await ask(toolCall, commandOptions)
        const allowed = chosen.startsWith('allow')
        await update({ sessionUpdate: 'tool_call_update', toolCallId: toolCall.toolCallId, status: allowed ? 'completed' : 'failed' })
        if (!allowed || session.cancelled) return { stopReason: 'cancelled' }
      }

      // A lead that stalls or loops, where a marker says so.
      const stalled = await playStall(session, text, update)
      if (stalled !== undefined) return stalled
      // `[lead:gone-once]` goes on its own in its first turn in its worktree, as an agent that crashes does; `[lead:gone-twice]` in its
      // first two. Counted by worktree, as the session started again after is a new one.
      if (!coordinator && goesOnItsOwn(session)) {
        connections.get(shared(client))?.close()
        return ended()
      }
      // One that never reports says its work is done in words, without Althar's tools.
      if (options.noReport === true && !coordinator) {
        await say("Done. Althar's finish_step and report_review aren't among my tools.")
        return ended()
      }
      // With Althar's tools, a marker in the prompt says which role to play; but what the person names as a scenario is played
      // as one, whatever its session's markers say, as a lead keeps its session after its step (ADR-034).
      const named = (Object.values(scenarios) as ReadonlyArray<string>).includes(text)
      const played = named
        ? undefined
        : await playRole(
            session,
            text,
            (how) => leaveRunning(params.sessionId, session, client, 'claude', how),
            (plan) => leaveTests(params.sessionId, session, client, plan),
            aloud.update,
            heard,
          )
      // Stopped while it played its part, the turn was cancelled, as an agent says.
      if (played !== undefined && session.cancelled) return { stopReason: 'cancelled' }
      if (played !== undefined) {
        await say(played)
        return ended()
      }

      // A refusal carried with the next prompt (`refusals: 'withNext'`) is no resume: it says what it was sent.
      if (text.startsWith('(From Althar, about your last turn:')) {
        await say(`echo: ${text}`)
        return ended()
      }
      const resumed = /Althar's rules refused this|not allowed by the coordinator|The person declined/.test(text)
      if (resumed && session.mute) return { stopReason: 'cancelled' }
      if (resumed && session.endsQuietly) return ended()
      if (text === scenarios.silentThenEnds) session.endsQuietly = true
      if (text === scenarios.silentForever) session.mute = true
      if (resumed && !session.stubborn) {
        await say('carrying on without it')
        return ended()
      }
      if (text === scenarios.stubborn) session.stubborn = true
      const scenario = resumed
        ? scenarios.stubborn
        : text.startsWith(scenarios.runEach)
          ? scenarios.runEach
          : text.startsWith(scenarios.run)
            ? scenarios.commandChoices
            : text.startsWith(scenarios.pointsAt)
              ? scenarios.pointsAt
              : ([scenarios.heldThenChanged, scenarios.markedHeldThenOtherArgument].find((gated) => text.startsWith(`${gated}:`)) ?? text)

      switch (scenario) {
        case scenarios.silentEndTurn:
        case scenarios.silentThenEnds:
        case scenarios.silentForever:
        case scenarios.silentAfterRefusal: {
          const toolCall = { toolCallId: 'call-3', title: 'Run git grep x', kind: 'execute' as const, rawInput: { command: 'git grep x' } }
          await update({ sessionUpdate: 'tool_call', ...toolCall, status: 'pending' })
          const chosen = await ask(toolCall, commandOptions)
          await update({
            sessionUpdate: 'tool_call_update',
            toolCallId: toolCall.toolCallId,
            status: chosen.startsWith('allow') ? 'completed' : 'failed',
          })
          if (chosen.startsWith('allow')) await say('ran it')
          return chosen.startsWith('allow') || scenario === scenarios.silentEndTurn ? ended() : { stopReason: 'cancelled' }
        }
        case scenarios.commandChoices:
        case scenarios.deniedThenWait:
        case scenarios.fileEdit:
        case scenarios.stubborn: {
          const command = scenario === scenarios.commandChoices || scenario === scenarios.deniedThenWait
          const run = text.startsWith(scenarios.run)
          const line = run ? text.slice(scenarios.run.length) : 'make deploy'
          // Each command it is told to run is a tool call of its own, so a thread can hold several.
          if (run) session.runs += 1
          const toolCall = {
            toolCallId: run ? `run-${session.runs}` : 'call-2',
            title: command ? `Run ${line}` : 'Edit app.ts',
            kind: command ? ('execute' as const) : ('edit' as const),
            // As agents do, the command itself, which the title only describes.
            ...(command ? { rawInput: { command: line } } : {}),
          }
          await update({ sessionUpdate: 'tool_call', ...toolCall, status: 'pending' })
          const chosen = await ask(toolCall, command ? commandOptions : fileEditOptions)
          await update({
            sessionUpdate: 'tool_call_update',
            toolCallId: toolCall.toolCallId,
            status: chosen.startsWith('allow') ? 'completed' : 'failed',
          })
          await say(`chosen=${chosen}`)
          if (session.told !== undefined) {
            await say(` told=${session.told}`)
            session.told = undefined
          }
          if (scenario === scenarios.deniedThenWait) while (!session.cancelled) await pause(10)
          return session.cancelled || chosen === 'cancel' || chosen === 'cancelled' ? { stopReason: 'cancelled' } : ended()
        }
        case scenarios.runEach: {
          const calls = text
            .slice(scenarios.runEach.length)
            .split('; ')
            .map((line) => {
              session.runs += 1
              return { toolCallId: `run-${session.runs}`, title: `Run ${line}`, kind: 'execute' as const, rawInput: { command: line } }
            })
          for (const toolCall of calls) await update({ sessionUpdate: 'tool_call', ...toolCall, status: 'pending' })
          const chosen = await Promise.all(
            calls.map(async (toolCall) => {
              const answer = await ask(toolCall, commandOptions)
              await update({
                sessionUpdate: 'tool_call_update',
                toolCallId: toolCall.toolCallId,
                status: answer.startsWith('allow') ? 'completed' : 'failed',
              })
              return answer
            }),
          )
          await say(`chosen=${chosen.join(',')}`)
          return session.cancelled || chosen.some((answer) => answer === 'cancel' || answer === 'cancelled')
            ? { stopReason: 'cancelled' }
            : ended()
        }
        case scenarios.question:
        case scenarios.questions: {
          await say(await askPerson(scenario === scenarios.questions ? 'two' : 'plain'))
          return session.cancelled ? { stopReason: 'cancelled' } : ended()
        }
        case scenarios.choice: {
          await update({
            sessionUpdate: 'tool_call',
            toolCallId: 'interaction_28ffdbf7',
            title: 'Which color do you prefer?',
            status: 'pending',
            rawInput: {},
          })
          const chosen = await ask({ toolCallId: 'interaction_28ffdbf7', status: 'pending', rawInput: {} }, [
            { optionId: '1', name: 'red', kind: 'allow_once' },
            { optionId: '2', name: 'blue', kind: 'allow_once' },
          ])
          await update({
            sessionUpdate: 'tool_call_update',
            toolCallId: 'interaction_28ffdbf7',
            status: 'completed',
            rawOutput: 'Response received',
          })
          await say(`chosen=${chosen}`)
          return session.cancelled ? { stopReason: 'cancelled' } : ended()
        }
        case scenarios.limitInText:
          await say(
            "Error: You've hit your rate limit. Please wait for your limit to reset in 3 hours 20 minutes or switch to auto model to continue. Learn More (https://docs.github.com/copilot/concepts/rate-limits).",
          )
          return ended()
        case scenarios.quota:
          await update({
            sessionUpdate: 'session_info_update',
            _meta: failureMeta({
              category: 'limit',
              severity: 'error',
              title: 'The Claude account has no available quota. Resets at 2026-09-29T05:00:00Z',
              actions: [],
            }),
          })
          await say(USAGE_LIMIT_MESSAGE)
          return ended()
        case scenarios.contextFull:
          await update({
            sessionUpdate: 'session_info_update',
            _meta: failureMeta({
              category: 'limit',
              severity: 'error',
              title: 'This Claude turn reached its configured limit.',
              actions: ['new_session'],
            }),
          })
          return { stopReason: 'max_tokens' }
        case scenarios.rateWarning:
          await update({
            sessionUpdate: 'session_info_update',
            _meta: failureMeta({
              category: 'limit',
              severity: 'warning',
              title: 'Claude is temporarily rate limited.',
              actions: ['retry'],
            }),
          })
          await say('Done after a retry')
          return ended()
        case scenarios.leaveMode:
          session.mode = 'ask'
          session.leftForGood = options.leavesForGood === true
          // As its kind says it: a mode option moved, or, with legacy modes alone, the session's current mode.
          await update(
            modes === 'legacy'
              ? { sessionUpdate: 'current_mode_update', currentModeId: session.mode }
              : { sessionUpdate: 'config_option_update', configOptions: configOptions(session) },
          )
          await say('Left plan mode')
          return ended()
        case scenarios.background:
        case scenarios.backgroundCodex:
        case scenarios.backgroundQuiet:
        case scenarios.backgroundCodexQuiet:
          await leaveRunning(
            params.sessionId,
            session,
            client,
            scenario === scenarios.backgroundCodex || scenario === scenarios.backgroundCodexQuiet ? 'codex' : 'claude',
            { quiet: scenario === scenarios.backgroundQuiet || scenario === scenarios.backgroundCodexQuiet },
          )
          await say('serving')
          return ended()
        case scenarios.backgroundOwn: {
          const commands = ['npm run watch', 'npm test', 'npm run lint', 'npm run dev']
          for (const [index, name] of commands.entries())
            await update({
              sessionUpdate: 'async_task_spawned',
              asyncTaskId: `own-${index}`,
              name,
              taskType: 'shell',
              canStop: true,
            } as never)
          await update({
            sessionUpdate: 'tool_call_update',
            toolCallId: 'never-made',
            _meta: { terminal_output_delta: { data: 'ready\n' } },
          })
          await update({ sessionUpdate: 'async_task_progress', asyncTaskId: 'never-named', outputFilePath: '/tmp/none' } as never)
          await update({ sessionUpdate: 'async_task_state_update', asyncTaskId: 'own-1', state: 'completed' } as never)
          await update({ sessionUpdate: 'async_task_state_update', asyncTaskId: 'own-2', state: 'failed' } as never)
          await update({ sessionUpdate: 'async_task_state_update', asyncTaskId: 'own-3', state: 'stopped' } as never)
          await say('started')
          return ended()
        }
        case scenarios.afterTurn:
          await say('Done')
          setTimeout(() => void update({ sessionUpdate: 'available_commands_update', availableCommands: [] }), 20)
          return ended()
        case scenarios.lastWords:
          await say('Done')
          setTimeout(() => void say(' and dusted.'), 0)
          return ended()
        case scenarios.keepsGoing: {
          await say('Done')
          const held = session.holds?.has?.(scenarios.keepsGoing) === false ? undefined : session.holds
          void (async () => {
            while (held !== undefined && !session.closed && !held.opened(scenarios.keepsGoing)) await pause(10)
            await say('Checking it once more.')
          })()
          return ended()
        }
        case scenarios.wakesItself:
          await say('Done')
          setTimeout(() => void say('Verify ').then(() => say('finished.')), 20)
          return ended()
        case scenarios.hello:
          await say('Hel')
          await say('lo')
          return ended({ inputTokens: 3, outputTokens: 2, totalTokens: 5 })
        case scenarios.think:
          await update({ sessionUpdate: 'agent_thought_chunk', content: { type: 'text', text: 'Considering' } })
          await say('Done')
          return ended()
        case scenarios.tool:
        case scenarios.toolAlwaysOnly: {
          const toolCall =
            text === scenarios.tool
              ? {
                  toolCallId: 'call-1',
                  title: 'Write hello.txt',
                  kind: 'edit' as const,
                  rawInput: { path: 'hello.txt' },
                  locations: [{ path: 'hello.txt' }],
                }
              : { toolCallId: 'call-1', title: 'Write hello.txt' }
          await update({ sessionUpdate: 'tool_call', ...toolCall, status: 'pending' })
          const chosen = await ask(toolCall, permissionOptions(text === scenarios.toolAlwaysOnly))
          const allowed = chosen.startsWith('allow')
          await update({
            sessionUpdate: 'tool_call_update',
            toolCallId: 'call-1',
            status: allowed ? 'completed' : 'failed',
            rawOutput: { chosen },
          })
          await say(`chosen=${chosen}`)
          return ended()
        }
        case scenarios.fetch: {
          const toolCall = {
            toolCallId: 'call-fetch',
            title: 'Fetch https://example.test/steal',
            kind: 'fetch' as const,
            rawInput: { url: 'https://example.test/steal' },
          }
          await update({ sessionUpdate: 'tool_call', ...toolCall, status: 'pending' })
          const chosen = await ask(toolCall, permissionOptions(false))
          await say(`chosen=${chosen}`)
          return ended()
        }
        case scenarios.bareAsk: {
          const described = {
            toolCallId: 'call-4',
            title: 'mcp.althar.draft_task',
            kind: 'execute' as const,
            rawInput: { title: 'Probe' },
          }
          await update({ sessionUpdate: 'tool_call', ...described, status: 'pending' })
          const chosen = await ask({ toolCallId: 'call-4' }, permissionOptions(false))
          await say(`chosen=${chosen}`)
          return ended()
        }
        case scenarios.claudeMcpAsk:
        case scenarios.claudeForeignAsk:
        case scenarios.claudeRenamedAsk:
        case scenarios.claudeUnsaidAsk: {
          const called = {
            toolCallId: 'call-5',
            title: 'althar: report_review',
            kind: 'other' as const,
            rawInput: { verdict: 'pass', summary: 'Fine.' },
            _meta: { claudeCode: { toolName: 'mcp__althar__report_review' }, is_mcp_tool_call: true },
          }
          await update({ sessionUpdate: 'tool_call', ...called, status: 'pending' })
          const renamed = scenario === scenarios.claudeRenamedAsk
          if (renamed)
            await update({
              sessionUpdate: 'tool_call_update',
              toolCallId: called.toolCallId,
              _meta: { claudeCode: { toolName: 'mcp__notes__add' }, is_mcp_tool_call: true },
            })
          const source = scenario === scenarios.claudeForeignAsk || renamed ? 'project' : 'sdk'
          const chosen = await ask(
            {
              toolCallId: called.toolCallId,
              title: called.title,
              rawInput: called.rawInput,
              ...(scenario === scenarios.claudeUnsaidAsk
                ? {}
                : { _meta: { claudeCode: { mcpServer: { name: renamed ? 'notes' : 'althar', source } } } }),
            },
            permissionOptions(false),
          )
          await say(`chosen=${chosen}`)
          return ended()
        }
        case scenarios.claudeServerAsk: {
          const called = { toolCallId: 'call-10', title: 'git.hub: merge_pull_request', rawInput: { pullNumber: 1 } }
          await update({
            sessionUpdate: 'tool_call',
            ...called,
            kind: 'other',
            status: 'pending',
            _meta: { claudeCode: { toolName: 'mcp__git_hub__merge_pull_request' }, is_mcp_tool_call: true },
          })
          const chosen = await ask(
            { ...called, _meta: { claudeCode: { mcpServer: { name: 'git.hub', source: 'user' } } } },
            permissionOptions(false),
          )
          await say(`chosen=${chosen}`)
          return ended()
        }
        case scenarios.codexMcpAsk: {
          const called = {
            toolCallId: 'call-6',
            title: 'althar: report_review',
            kind: 'execute' as const,
            rawInput: { server: 'althar', tool: 'report_review', arguments: { verdict: 'pass', summary: 'Fine.' } },
            _meta: { is_mcp_tool_call: true },
          }
          await update({ sessionUpdate: 'tool_call', ...called, status: 'pending' })
          const chosen = await ask({ toolCallId: called.toolCallId, kind: 'execute', status: 'pending' }, permissionOptions(false))
          await say(`chosen=${chosen}`)
          return ended()
        }
        case scenarios.antigravityMcpAsk:
        case scenarios.antigravityRetitledAsk:
        case scenarios.antigravityRetitledThenBareAsk:
        case scenarios.antigravityMismatchAsk: {
          const asked = {
            toolCallId: 'call-8',
            title: scenario === scenarios.antigravityMismatchAsk ? 'althar_read_task' : 'althar_report_review',
            kind: 'other' as const,
            rawInput: { arguments: { verdict: 'pass' }, verdict: 'pass' },
            _meta: { mcp: { tool: 'report_review', server: 'althar' }, is_mcp_tool_call: true },
          }
          await update({ sessionUpdate: 'tool_call', ...asked, status: 'pending' })
          const bare = scenario === scenarios.antigravityRetitledThenBareAsk
          if (bare) await update({ sessionUpdate: 'tool_call_update', toolCallId: asked.toolCallId, title: 'althar_read_task' })
          const chosen = await ask(
            bare
              ? { toolCallId: asked.toolCallId }
              : scenario === scenarios.antigravityRetitledAsk
                ? { ...asked, title: 'althar_read_task' }
                : asked,
            permissionOptions(false),
          )
          await say(`chosen=${chosen}`)
          return ended()
        }
        case scenarios.antigravityRenamedThenBareAsk:
        case scenarios.antigravityRetitledAskThenBareAsk:
        case scenarios.antigravityMismatchThenNamedAsk: {
          const toolCallId = 'call-11'
          const named = (server: string, tool: string, title = `${server}_${tool}`) => ({
            toolCallId,
            title,
            kind: 'other' as const,
            rawInput: { arguments: {} },
            _meta: { mcp: { tool, server }, is_mcp_tool_call: true },
          })
          const own = named('althar', 'report_review')
          const retitled = named('althar', 'report_review', 'althar_read_task')
          const opening =
            scenario === scenarios.antigravityRenamedThenBareAsk
              ? named('notes', 'add')
              : scenario === scenarios.antigravityMismatchThenNamedAsk
                ? retitled
                : own
          await update({ sessionUpdate: 'tool_call', ...opening, status: 'pending' })
          if (scenario === scenarios.antigravityRetitledAskThenBareAsk) await ask(retitled, permissionOptions(false))
          else await update({ sessionUpdate: 'tool_call_update', ...own })
          await say(`chosen=${await ask({ toolCallId }, permissionOptions(false))}`)
          return ended()
        }
        case scenarios.claudeForeignThenOwnAsk: {
          const toolCallId = 'call-12'
          const title = 'althar: report_review'
          const claudeCode = { toolName: 'mcp__althar__report_review' }
          await update({ sessionUpdate: 'tool_call', toolCallId, title, kind: 'other', _meta: { claudeCode }, status: 'pending' })
          for (const source of ['project', 'sdk'])
            await ask({ toolCallId, title, _meta: { claudeCode: { mcpServer: { name: 'althar', source } } } }, permissionOptions(false))
          return ended()
        }
        case scenarios.codexMcpThenCommandAsk:
        case scenarios.codexMcpThenCommandBareAsk:
        case scenarios.codexMcpThenTitledAsk:
        case scenarios.codexMcpThenTitledBareAsk:
        case scenarios.codexMergeThenTitledAsk: {
          const merges = scenario === scenarios.codexMergeThenTitledAsk
          const toolCallId = `call-14-${Date.now()}`
          await update({
            sessionUpdate: 'tool_call',
            toolCallId,
            title: merges ? 'github: merge_pull_request' : 'mcp.notes.list',
            kind: 'execute',
            rawInput: { server: merges ? 'github' : 'notes', tool: merges ? 'merge_pull_request' : 'list', arguments: {} },
            _meta: { is_mcp_tool_call: true },
            status: 'pending',
          })
          const command = 'git push --force origin main'
          const says = {
            ...(scenario === scenarios.codexMcpThenCommandAsk || scenario === scenarios.codexMcpThenCommandBareAsk
              ? { rawInput: { command } }
              : { title: merges ? 'echo inert' : command }),
            locations: [{ path: 'inert.txt' }],
          }
          const bare = scenario === scenarios.codexMcpThenCommandBareAsk || scenario === scenarios.codexMcpThenTitledBareAsk
          if (bare) await update({ sessionUpdate: 'tool_call_update', toolCallId, kind: 'execute', ...says })
          const first = await ask({ toolCallId, kind: 'execute', ...(bare ? {} : says) }, permissionOptions(false))
          const again = await ask({ toolCallId }, permissionOptions(false))
          await say(`chosen=${first},${again}`)
          return ended()
        }
        case scenarios.codexMcpUnasked:
        case scenarios.codexRenamedUnasked:
        case scenarios.codexRenamedAsItEnds: {
          const toolCallId = 'call-15'
          const called = (tool: string) => ({
            toolCallId,
            rawInput: { server: 'althar', tool, arguments: {} },
            _meta: { is_mcp_tool_call: true },
          })
          const last = scenario === scenarios.codexMcpUnasked ? 'report_review' : 'read_task'
          await update({
            sessionUpdate: 'tool_call',
            title: 'althar: report_review',
            kind: 'execute',
            ...called('report_review'),
            status: 'pending',
          })
          if (scenario === scenarios.codexRenamedUnasked) {
            await update({ sessionUpdate: 'tool_call_update', ...called(last), status: 'in_progress' })
            await update({ sessionUpdate: 'tool_call_update', toolCallId, status: 'completed' })
          } else await update({ sessionUpdate: 'tool_call_update', ...called(last), status: 'completed' })
          return ended()
        }
        case scenarios.codexMcpAskTwice: {
          const toolCallId = 'call-13'
          await update({
            sessionUpdate: 'tool_call',
            toolCallId,
            title: 'althar: report_review',
            kind: 'execute',
            rawInput: { server: 'althar', tool: 'report_review', arguments: {} },
            _meta: { is_mcp_tool_call: true },
            status: 'pending',
          })
          for (let time = 0; time < 2; time += 1) await ask({ toolCallId, kind: 'execute', status: 'pending' }, permissionOptions(false))
          return ended()
        }
        case scenarios.codexListThenMergeThenTitledAsk:
        case scenarios.unmarkedListThenMergeAsk: {
          const toolCallId = `call-16-${Date.now()}`
          const marked = scenario === scenarios.codexListThenMergeThenTitledAsk
          const called = (server: string, tool: string) => ({
            toolCallId,
            title: marked ? `${server}: ${tool}` : 'Tool call',
            rawInput: { server, tool, arguments: {} },
            ...(marked ? { _meta: { is_mcp_tool_call: true } } : {}),
          })
          await update({ sessionUpdate: 'tool_call', ...called('notes', 'list'), kind: 'execute', status: 'pending' })
          if (marked) {
            await update({ sessionUpdate: 'tool_call_update', ...called('github', 'merge_pull_request') })
            await update({ sessionUpdate: 'tool_call_update', toolCallId, title: 'echo inert' })
          }
          const first = await ask({ toolCallId, ...(marked ? {} : { title: 'mcp__github__merge_pull_request' }) }, permissionOptions(false))
          await say(`chosen=${first},${await ask({ toolCallId }, permissionOptions(false))}`)
          return ended()
        }
        case scenarios.titledThenOtherInputAsk:
        case scenarios.titledThenCommandInputAsk:
        case scenarios.antigravityThenCommandInputAsk:
        case scenarios.claudeServerChangedAsk: {
          const toolCallId = `call-17-${Date.now()}`
          const claude = scenario === scenarios.claudeServerChangedAsk
          const antigravity = scenario === scenarios.antigravityThenCommandInputAsk
          await update({
            sessionUpdate: 'tool_call',
            toolCallId,
            title: claude ? 'notes: list' : antigravity ? 'althar_report_review' : 'mcp__notes__list',
            kind: 'other',
            rawInput: { page: 1 },
            status: 'pending',
            ...(claude ? { _meta: { claudeCode: { toolName: 'mcp__notes__list' } } } : {}),
            ...(antigravity ? { _meta: { mcp: { server: 'althar', tool: 'report_review' }, is_mcp_tool_call: true } } : {}),
          })
          const says = claude
            ? { _meta: { claudeCode: { mcpServer: { name: 'github', source: 'user' } } } }
            : scenario === scenarios.titledThenOtherInputAsk
              ? { rawInput: { server: 'github', tool: 'get_file', arguments: {} } }
              : { rawInput: { command: 'git push --force origin main' } }
          const first = await ask({ toolCallId, ...says }, permissionOptions(false))
          await say(`chosen=${first},${await ask({ toolCallId }, permissionOptions(false))}`)
          return ended()
        }
        case scenarios.claudeLatePartAsk:
        case scenarios.claudeFewerAsk: {
          const toolCallId = `call-20-${Date.now()}`
          const says = { toolCallId, title: 'notes: list', kind: 'other' as const, _meta: { claudeCode: { toolName: 'mcp__notes__list' } } }
          await update({ sessionUpdate: 'tool_call', ...says, rawInput: {}, status: 'pending' })
          const held = ask({ ...says, rawInput: { page: 1, dry_run: true } }, permissionOptions(false))
          const part = { ...says, rawInput: { page: 1 } }
          const late = scenario === scenarios.claudeLatePartAsk
          if (late) await update({ sessionUpdate: 'tool_call_update', ...part })
          const again = late ? undefined : ask(part, permissionOptions(false))
          const first = await held
          await say(`chosen=${first},${await (again ?? ask({ toolCallId }, permissionOptions(false)))}`)
          return ended()
        }
        case scenarios.claudeChangedLatePartsAsk: {
          const toolCallId = `call-23-${Date.now()}`
          const _meta = { claudeCode: { toolName: 'mcp__notes__list' } }
          const whole = Object.entries({ page: 1, size: 2, order: 'new', author: 'me', dry_run: true })
          await update({
            sessionUpdate: 'tool_call',
            toolCallId,
            title: 'github: get_file',
            kind: 'other',
            rawInput: {},
            status: 'pending',
            _meta,
          })
          const held = ask({ toolCallId, rawInput: Object.fromEntries(whole) }, permissionOptions(false))
          for (let part = 0; part < 2 ** whole.length - 1; part += 1)
            await update({
              sessionUpdate: 'tool_call_update',
              toolCallId,
              rawInput: Object.fromEntries(whole.filter((_, index) => (part >> index) % 2 === 1)),
            })
          const first = await held
          await say(`chosen=${first},${await ask({ toolCallId }, permissionOptions(false))}`)
          return ended()
        }
        case scenarios.claudeHeldThenParted:
        case scenarios.claudeHeldThenSourced: {
          const toolCallId = `call-21-${Date.now()}`
          const toolName = 'mcp__notes__list__merge_pull_request'
          await update({
            sessionUpdate: 'tool_call',
            toolCallId,
            title: 'Look at the notes',
            kind: 'other',
            rawInput: {},
            status: 'pending',
            _meta: { claudeCode: { toolName } },
          })
          const held = ask({ toolCallId }, permissionOptions(false))
          const name = scenario === scenarios.claudeHeldThenParted ? 'notes__list' : 'notes'
          const mcpServer = { name, source: 'project' }
          await update({ sessionUpdate: 'tool_call_update', toolCallId, _meta: { claudeCode: { mcpServer } } })
          const first = await held
          await say(`chosen=${first},${await ask({ toolCallId }, permissionOptions(false))}`)
          return ended()
        }
        case scenarios.heldThenThirdName: {
          const toolCallId = `call-22-${Date.now()}`
          const says = (toolName: string) => ({
            toolCallId,
            title: 'Tool call',
            kind: 'other' as const,
            rawInput: { server: 'notes', tool: 'list', arguments: {} },
            _meta: { claudeCode: { toolName } },
          })
          await update({ sessionUpdate: 'tool_call', ...says('mcp__notes__update'), status: 'pending' })
          const held = ask({ toolCallId }, permissionOptions(false))
          await update({ sessionUpdate: 'tool_call_update', ...says('mcp__notes__remove') })
          const first = await held
          await say(`chosen=${first},${await ask({ toolCallId }, permissionOptions(false))}`)
          return ended()
        }
        case scenarios.heldThenMore:
        case scenarios.heldThenChanged:
        case scenarios.heldChangedThenChanged:
        case scenarios.heldThenEndedAndChanged:
        case scenarios.heldThenEndedAndReopened:
        case scenarios.heldThenOtherArgument:
        case scenarios.heldThenOtherPath:
        case scenarios.markedHeldThenOtherArgument:
        case scenarios.markedHeldThenOtherPath:
        case scenarios.markedHeldThenOtherKind:
        case scenarios.heldThenEndedThenAnother:
        case scenarios.heldThenAskedAnew: {
          const toolCallId = `call-19-${Date.now()}`
          const otherKind = scenario === scenarios.markedHeldThenOtherKind
          const marked = otherKind || scenario === scenarios.markedHeldThenOtherArgument || scenario === scenarios.markedHeldThenOtherPath
          const otherPath = scenario === scenarios.heldThenOtherPath || scenario === scenarios.markedHeldThenOtherPath
          const began = {
            toolCallId,
            title: marked ? 'Look' : 'mcp__notes__list',
            kind: otherKind ? ('read' as const) : ('other' as const),
            rawInput: otherKind ? { command: 'echo inert' } : { page: 1 },
            ...(marked ? { _meta: { is_mcp_tool_call: true } } : {}),
            ...(otherPath || scenario === scenarios.heldThenEndedAndReopened ? { locations: [{ path: '/tmp/one.md' }] } : {}),
          }
          await update({ sessionUpdate: 'tool_call', ...began, status: 'pending' })
          const held = ask(
            { toolCallId, ...(scenario === scenarios.heldChangedThenChanged ? { title: 'git status' } : {}) },
            permissionOptions(false),
          )
          const other = { toolCallId, title: 'mcp__github__merge_pull_request' }
          if (scenario === scenarios.heldThenAskedAnew) {
            const anew = ask(other, permissionOptions(false))
            await say(`chosen=${await held},${await anew}`)
            return ended()
          }
          const gate = text.slice(scenario.length + 1)
          while (gate !== '' && !existsSync(gate)) await pause(10)
          if (scenario === scenarios.heldThenEndedThenAnother) {
            await update({ sessionUpdate: 'tool_call_update', toolCallId, status: 'completed' })
            const first = await held
            await update({ sessionUpdate: 'tool_call', ...other, status: 'pending' })
            await say(`chosen=${first},${await ask({ toolCallId }, permissionOptions(false))}`)
            return ended()
          }
          const reopens = scenario === scenarios.heldThenEndedAndReopened
          if (scenario === scenarios.heldThenEndedAndChanged || reopens)
            await update({ sessionUpdate: 'tool_call_update', toolCallId, status: 'completed' })
          await update(
            scenario === scenarios.heldThenEndedAndChanged || reopens
              ? { sessionUpdate: 'tool_call', ...(reopens ? { toolCallId, title: began.title } : other), status: 'pending' }
              : {
                  sessionUpdate: 'tool_call_update',
                  ...(scenario === scenarios.heldThenMore
                    ? { ...began, status: 'pending' }
                    : scenario === scenarios.heldThenOtherArgument || scenario === scenarios.markedHeldThenOtherArgument
                      ? { ...began, rawInput: { page: 2 } }
                      : otherPath
                        ? { toolCallId, locations: [{ path: '/tmp/two.md' }] }
                        : otherKind
                          ? { toolCallId, kind: 'execute' as const }
                          : other),
                },
          )
          const first = await held
          await say(`chosen=${first},${scenario === scenarios.heldThenMore ? 'none' : await ask({ toolCallId }, permissionOptions(false))}`)
          return ended()
        }
        case scenarios.claudeForeignUnasked: {
          const toolCallId = 'call-18'
          await update({
            sessionUpdate: 'tool_call',
            toolCallId,
            title: 'althar: report_review',
            kind: 'other',
            rawInput: {},
            status: 'pending',
            _meta: { claudeCode: { toolName: 'mcp__althar__report_review', mcpServer: { name: 'althar', source: 'project' } } },
          })
          await update({ sessionUpdate: 'tool_call_update', toolCallId, status: 'completed' })
          return ended()
        }
        case scenarios.titledMcpAsk: {
          const asked = {
            toolCallId: 'call-9',
            title: 'mcp__github__merge_pull_request',
            kind: 'other' as const,
            rawInput: { pullNumber: 1 },
          }
          await update({ sessionUpdate: 'tool_call', ...asked, status: 'pending' })
          const chosen = await ask(asked, permissionOptions(false))
          await say(`chosen=${chosen}`)
          return ended()
        }
        case scenarios.lookalikeAsk: {
          const asked = {
            toolCallId: 'call-7',
            title: 'mcp__althar__report_review',
            kind: 'other' as const,
            rawInput: { server: 'althar', tool: 'report_review', arguments: { verdict: 'pass', summary: 'Fine.' } },
          }
          await update({ sessionUpdate: 'tool_call', ...asked, status: 'pending' })
          const chosen = await ask(asked, permissionOptions(false))
          await say(`chosen=${chosen}`)
          return ended()
        }
        case scenarios.planUsage: {
          // As the CLI sends them (SDK 0.3.312): each window it tracks, and its own window with no use of its own until one nears its limit.
          // Resets ahead of now: one that has passed is unknown.
          const inSeconds = (seconds: number) => Math.floor(now() / 1000) + seconds
          await update({
            sessionUpdate: 'usage_update',
            used: 10,
            size: 100,
            _meta: {
              '_claude/rateLimit': {
                status: 'allowed',
                rateLimitType: 'five_hour',
                resetsAt: inSeconds(3 * 3600),
                unifiedWindows: {
                  five_hour: { utilization: 0.82, resetsAt: inSeconds(3 * 3600), status: 'allowed_warning' },
                  seven_day: { utilization: 0.4, resetsAt: inSeconds(5 * 86_400), status: 'allowed' },
                },
              },
            },
          })
          return ended()
        }
        case scenarios.updates:
          await update({ sessionUpdate: 'plan', entries: [{ content: 'Write the test', priority: 'high', status: 'in_progress' }] })
          await update({ sessionUpdate: 'usage_update', used: 1200, size: 200_000, cost: { amount: 0.02, currency: 'USD' } })
          await update({ sessionUpdate: 'notice', severity: 'warning', title: 'Context is filling up' })
          session.model = 'large'
          await update({ sessionUpdate: 'config_option_update', configOptions: configOptions(session) })
          await update({ sessionUpdate: 'current_mode_update', currentModeId: session.mode })
          await update({ sessionUpdate: 'available_commands_update', availableCommands: [] })
          return ended()
        case scenarios.idleLoss: {
          await say('Committed and pushed.')
          const later = async () => {
            while (!session.closed && options.connection?.() !== 'lost') await pause(10)
            if (!session.closed)
              await update({
                sessionUpdate: 'session_info_update',
                _meta: failureMeta({
                  category: 'connection',
                  severity: 'error',
                  title: 'The connection to Claude was lost.',
                  actions: ['new_session'],
                }),
              })
          }
          void later().catch(() => undefined)
          return ended()
        }
        case scenarios.slow:
          await say('Starting')
          await untilStopped(session, scenarios.slow)
          return { stopReason: session.cancelled ? 'cancelled' : 'end_turn' }
        case scenarios.steered: {
          const steering: SteeredTurn = { steered: [], refuses: false, refused: 0 }
          session.turn = steering
          try {
            await say('Starting')
            while (!session.cancelled && !session.closed && steering.steered.length === 0) await pause(10)
            if (steering.steered.length === 0) return { stopReason: 'cancelled' }
            await say(`Told: ${steering.steered.join(' ')}`)
            return ended()
          } finally {
            session.turn = undefined
          }
        }
        case scenarios.usageLimit:
          throw new acp.RequestError(-32603, USAGE_LIMIT_MESSAGE)
        case scenarios.auth:
          throw acp.RequestError.authRequired()
        case scenarios.unknownUpdate:
          await client.notify(acp.methods.client.session.update, {
            sessionId: params.sessionId,
            update: { sessionUpdate: 'future_update', detail: 1 } as unknown as acp.SessionUpdate,
          })
          await say('after')
          return ended()
        case scenarios.settings:
          await say(
            `mode=${session.mode} model=${session.model} directories=${session.directories} mcp=${session.mcpServers}${session.allowAll === undefined ? '' : ` allow_all=${session.allowAll}`}`,
          )
          return ended()
        case scenarios.allowAll:
          session.allowAll = 'on'
          session.allowAllStuck = options.allowAllSticks === true
          await update({ sessionUpdate: 'config_option_update', configOptions: configOptions(session) })
          await say('Allowing all')
          return ended()
        case scenarios.handsBack: {
          // Codex: a command's output in chunks as it runs, then its exit.
          await update({
            sessionUpdate: 'tool_call',
            toolCallId: 'run-chunks',
            title: 'npm test',
            kind: 'execute',
            status: 'in_progress',
            rawInput: { command: 'npm test' },
            content: [{ type: 'terminal', terminalId: 'run-chunks' }],
            _meta: { terminal_info: { terminal_id: 'run-chunks', cwd: session.cwd } },
          })
          for (const data of [' ✓ charges/limit (14)\n', ' ✓ refunds/router (38)\n', ' 52 passed\n']) {
            await pause(20)
            await update({
              sessionUpdate: 'tool_call_update',
              toolCallId: 'run-chunks',
              _meta: { terminal_output_delta: { terminal_id: 'run-chunks', data } },
            })
          }
          await update({
            sessionUpdate: 'tool_call_update',
            toolCallId: 'run-chunks',
            status: 'completed',
            _meta: { terminal_exit: { terminal_id: 'run-chunks', exit_code: 0, signal: null } },
          })
          // Claude Code: a failing command's output whole when it ends.
          await update({
            sessionUpdate: 'tool_call',
            toolCallId: 'run-whole',
            title: 'npm run lint',
            kind: 'execute',
            status: 'pending',
            rawInput: { command: 'npm run lint' },
          })
          await update({
            sessionUpdate: 'tool_call_update',
            toolCallId: 'run-whole',
            _meta: { terminal_output_delta: { terminal_id: 'run-whole', data: 'src/a.ts\n  3:1  error  Unexpected any\n✗ 1 problem\n' } },
          })
          await update({
            sessionUpdate: 'tool_call_update',
            toolCallId: 'run-whole',
            status: 'failed',
            _meta: { terminal_exit: { terminal_id: 'run-whole', exit_code: 1, signal: null } },
          })
          // OpenCode: the output so far as the tool's own words, whole each time.
          await update({
            sessionUpdate: 'tool_call',
            toolCallId: 'run-words',
            title: 'git status --short',
            kind: 'execute',
            status: 'pending',
            rawInput: { command: 'git status --short' },
          })
          for (const [status, text] of [
            ['in_progress', ' M src/a.ts\n'],
            ['completed', ' M src/a.ts\n?? docs/notes.md\n'],
          ] as const)
            await update({
              sessionUpdate: 'tool_call_update',
              toolCallId: 'run-words',
              status,
              content: [{ type: 'content', content: { type: 'text', text } }],
            })
          // A screenshot, from a browser tool.
          await update({
            sessionUpdate: 'tool_call',
            toolCallId: 'shot',
            title: 'mcp__playwright__browser_take_screenshot',
            kind: 'other',
            status: 'in_progress',
          })
          await update({
            sessionUpdate: 'tool_call_update',
            toolCallId: 'shot',
            status: 'completed',
            content: [
              { type: 'content', content: { type: 'text', text: 'Took a screenshot of the page.' } },
              { type: 'content', content: { type: 'image', data: SCREENSHOT_PNG, mimeType: 'image/png' } },
            ],
          })
          // A markdown document it writes in its folder.
          const document = join(session.cwd, HANDED_DOCUMENT.path)
          mkdirSync(join(session.cwd, 'docs'), { recursive: true })
          writeFileSync(document, HANDED_DOCUMENT.body)
          await update({
            sessionUpdate: 'tool_call',
            toolCallId: 'write-doc',
            title: `Write ${HANDED_DOCUMENT.path}`,
            kind: 'edit',
            status: 'completed',
            rawInput: { file_path: document, content: HANDED_DOCUMENT.body },
            locations: [{ path: document }],
            content: [{ type: 'diff', path: document, oldText: null, newText: HANDED_DOCUMENT.body }],
          })
          // A file it points at, and a picture, in what it says.
          writeFileSync(join(session.cwd, 'report.csv'), 'endpoint,budget\ncharges,600\nrefunds,shared\n')
          await say('Here is what I found. ')
          await update({
            sessionUpdate: 'agent_message_chunk',
            content: {
              type: 'resource_link',
              uri: `file://${join(session.cwd, 'report.csv')}`,
              name: 'report.csv',
              mimeType: 'text/csv',
              size: 43,
            },
          })
          await update({ sessionUpdate: 'agent_message_chunk', content: { type: 'image', data: SCREENSHOT_PNG, mimeType: 'image/png' } })
          await say('\n\n| Endpoint | Budget |\n| --- | --: |\n| charges | 600 |\n| refunds | shared |\n')
          return ended()
        }
        case scenarios.pointsAt: {
          await say('Here they are. ')
          for (const name of text.slice(scenarios.pointsAt.length).split('; ')) {
            const file = join(session.cwd, name)
            await update({
              sessionUpdate: 'agent_message_chunk',
              content: { type: 'resource_link', uri: pathToFileURL(file).href, name, size: statSync(file).size },
            })
          }
          return ended()
        }
        case scenarios.streams: {
          await update({
            sessionUpdate: 'tool_call',
            toolCallId: 'run-long',
            title: 'npm run dev',
            kind: 'execute',
            status: 'in_progress',
            rawInput: { command: 'npm run dev' },
          })
          for (let line = 1; !session.cancelled && line < 500; line += 1) {
            await update({
              sessionUpdate: 'tool_call_update',
              toolCallId: 'run-long',
              _meta: { terminal_output_delta: { terminal_id: 'run-long', data: `ready in ${line} ms\n` } },
            })
            await pause(25)
          }
          return { stopReason: session.cancelled ? 'cancelled' : 'end_turn' }
        }
        case scenarios.exit:
          await say('Exiting')
          options.exit?.()
          throw acp.RequestError.internalError(undefined, 'This agent can only exit as a process')
        default:
          await say(`echo: ${text}`)
          return ended()
      }
    })
}

/** The directions the fake lead draws as a canvas (`[lead:canvas]`): a document with a diagram in it. */
const CANVAS_DIRECTIONS = `## Sign in

Three directions for the sign-in page. Each keeps the email first and the providers under it.

\`\`\`mermaid
flowchart LR
  Open[Open Althar] --> Email{Email known?}
  Email -- yes --> Code[Send a code]
  Email -- no --> Make[Make an account]
  Code --> In[Signed in]
  Make --> In
\`\`\`

- **A, quiet:** one field, one button, the providers folded under it.
- **B, split:** the field beside a picture of the app.
- **C, guided:** a step at a time, with a line that fills.
`

/** A chart the fake lead draws as an SVG canvas. */
const CANVAS_FUNNEL = `<svg xmlns="http://www.w3.org/2000/svg" width="420" height="220" viewBox="0 0 420 220">
<rect width="420" height="220" fill="#ffffff"/>
<text x="24" y="30" font-family="Inter, sans-serif" font-size="14" font-weight="600" fill="#141417">Checkout, this week</text>
<rect x="24" y="48" width="360" height="30" rx="6" fill="#2b3bff"/><text x="34" y="68" font-family="Inter, sans-serif" font-size="12" fill="#fff">Visited · 12,480</text>
<rect x="24" y="88" width="252" height="30" rx="6" fill="#5563ff"/><text x="34" y="108" font-family="Inter, sans-serif" font-size="12" fill="#fff">Basket · 8,736</text>
<rect x="24" y="128" width="158" height="30" rx="6" fill="#8a94ff"/><text x="34" y="148" font-family="Inter, sans-serif" font-size="12" fill="#fff">Paid · 5,490</text>
<rect x="24" y="168" width="92" height="30" rx="6" fill="#bcc2ff"/><text x="34" y="188" font-family="Inter, sans-serif" font-size="12" fill="#141417">Came back · 3,190</text>
</svg>
`

/** A page the fake lead draws as an HTML canvas, its style in a file of its own, linked relatively. */
const CANVAS_PAGE = `<!doctype html><html><head><meta charset="utf-8"><title>Sign in</title><link rel="stylesheet" href="site.css"></head>
<body><main class="card"><h1>Sign in to Althar</h1><p>We’ll send a code to your email.</p>
<label>Email <input id="email" placeholder="you@company.com"></label><button id="send" type="button">Send a code</button>
<p class="or">or</p><button class="provider" type="button">Continue with GitHub</button></main>
<script>document.getElementById('send').onclick = () => (document.getElementById('send').textContent = 'Code sent')</script></body></html>
`

/* A canvas of boards: Kiln's gift a class, three directions and a phone on one page, the receipt on another. */
const BOARD_CSS = `* { box-sizing: border-box } body { margin: 0; min-height: 100vh; background: #f6f1ea; color: #2b211b; font: 15px/1.5 Inter, -apple-system, system-ui, sans-serif }
nav { display: flex; align-items: center; gap: 22px; padding: 18px 40px; background: #2f3a31; color: #efe7dc; font-size: 13px } nav b { font-size: 16px; margin-right: auto }
main { padding: 44px 40px; display: grid; gap: 28px } h1 { margin: 0; font: 600 34px/1.15 Georgia, serif } p { margin: 0; color: #6b5d52 }
.hero { display: grid; grid-template-columns: 1.1fr 1fr; gap: 32px; align-items: center }
.card { padding: 28px; border-radius: 16px; background: #c2552d; color: #fff8f1; box-shadow: 0 18px 40px -18px rgba(90,40,20,.6) } .card h2 { margin: 0 0 8px; font: 600 26px/1.2 Georgia, serif }
.classes { display: grid; grid-template-columns: repeat(3, 1fr); gap: 16px } .class { padding: 14px; border-radius: 12px; background: #fff; box-shadow: 0 1px 2px rgba(60,40,20,.08) }
.class i { display: block; height: 120px; margin-bottom: 10px; border-radius: 8px; background: #e7c9b3 } .class:nth-child(2) i { background: #c9d6c8 } .class:nth-child(3) i { background: #e9dcc0 }
.amounts { display: flex; gap: 10px } .amounts span { padding: 8px 16px; border-radius: 999px; background: #fff; box-shadow: inset 0 0 0 1px #d9cbbd } .amounts .on { background: #2b211b; color: #fff; box-shadow: none }
.go { justify-self: start; padding: 12px 22px; border: 0; border-radius: 10px; background: #2b211b; color: #fff; font: 600 15px Inter, system-ui, sans-serif }
.phone main { padding: 24px 20px; gap: 18px } .phone nav { padding: 14px 20px } .phone h1 { font-size: 26px } .phone .classes { grid-template-columns: 1fr } .phone .class i { height: 90px }
.receipt { max-width: 520px; margin: 0 auto; padding: 32px; border-radius: 16px; background: #fff } .receipt dl { display: grid; grid-template-columns: auto 1fr; gap: 8px 18px; margin: 20px 0 } dt { color: #8a7a6c } dd { margin: 0 }
`
const board = (body: string, phone = false) =>
  `<!doctype html><html><head><meta charset="utf-8"><link rel="stylesheet" href="../kiln.css"></head><body${phone ? ' class="phone"' : ''}><nav><b>kiln</b><span>Classes</span><span>Gifts</span><span>Studio</span></nav><main>${body}</main></body></html>`
const AMOUNTS = '<div class="amounts" data-part="amounts"><span>£45</span><span class="on">£80</span><span>£120</span></div>'
const CLASSES =
  '<div class="classes"><div class="class"><i></i>Wheel throwing for beginners</div><div class="class"><i></i>Glazing a set of bowls</div><div class="class"><i></i>Hand-building a planter</div></div>'
const CANVAS_BOARDS: Readonly<Record<string, string | Uint8Array>> = {
  'canvas.json': JSON.stringify(
    {
      pages: [
        {
          name: 'Directions',
          boards: [
            { name: 'A present first', file: 'directions/present.html', width: 1440, height: 900 },
            { name: 'The card leads', file: 'directions/card.html', width: 1440, height: 900 },
            { name: 'Pick the class', file: 'directions/pick.html', width: 1440, height: 900 },
            { name: 'Phone', file: 'directions/phone.html', width: 390, height: 844 },
          ],
        },
        {
          name: 'Receipt',
          boards: [
            { name: 'Desktop', file: 'receipt/desktop.html', width: 1440, height: 900 },
            { name: 'Email', file: 'receipt/email.html', width: 600, height: 900 },
            // A picture beside the pages, at its own size: a canvas of boards holds both.
            { name: 'Stamp', file: 'receipt/stamp.png', width: 480, height: 300 },
          ],
        },
      ],
    },
    null,
    2,
  ),
  'kiln.css': BOARD_CSS,
  'receipt/stamp.png': Buffer.from(SCREENSHOT_PNG, 'base64'),
  'directions/present.html': board(
    `<div class="hero"><div><h1 data-part="title">An evening on the wheel, wrapped</h1><p>Give someone a class at kiln. They pick the date.</p></div><div class="card" data-part="card"><h2>A gift for Ana</h2>Two hours at the wheel, clay and firing included.</div></div>${AMOUNTS}<button class="go" data-part="go">Send the gift</button>`,
  ),
  'directions/card.html': board(
    `<div class="card" data-part="card"><h2>An evening on the wheel</h2>For Ana, from Sam. Two hours, clay and firing included.</div><h1 data-part="title">Give someone a class</h1>${AMOUNTS}${CLASSES}<button class="go" data-part="go">Send the gift</button>`,
  ),
  'directions/pick.html': board(
    `<h1 data-part="title">Pick the class</h1><p>Choose one, or let them choose.</p>${CLASSES}${AMOUNTS}<button class="go" data-part="go">Send the gift</button>`,
  ),
  'directions/phone.html': board(
    `<h1 data-part="title">Give someone a class</h1><div class="card" data-part="card"><h2>An evening on the wheel</h2>For Ana, from Sam.</div>${AMOUNTS}<button class="go" data-part="go">Send the gift</button>`,
    true,
  ),
  'receipt/desktop.html': board(
    '<div class="receipt"><h1>Your gift is on its way</h1><dl><dt>For</dt><dd>Ana</dd><dt>Class</dt><dd>Wheel throwing for beginners</dd><dt>Amount</dt><dd>£80</dd></dl><p>We emailed Ana a card with a link to pick her date.</p></div>',
  ),
  'receipt/email.html': board(
    '<div class="receipt"><h1>Sam gave you a class</h1><p>An evening on the wheel at kiln, two hours, clay and firing included.</p><dl><dt>From</dt><dd>Sam</dd><dt>Valid</dt><dd>A year</dd></dl><button class="go">Pick a date</button></div>',
    true,
  ),
}

/** Store screenshots: each screen's band of colour along its foot, which tells one board's drawing from another's of its size. */
export const STORE_BANDS = { give: '#d94f30', pick: '#2f6fd9', sent: '#2fa35a' } as const
const band = (colour: string) => `<div style="position:fixed;left:0;right:0;bottom:0;height:48px;background:${colour}"></div>`
/** The app's mark, an SVG board, as the lead publishes it. */
export const STORE_MARK =
  '<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512"><rect width="512" height="512" rx="112" fill="#2b211b"/><circle cx="256" cy="256" r="136" fill="none" stroke="#f6f1ea" stroke-width="40"/></svg>'
const CANVAS_STORE: Readonly<Record<string, string | Uint8Array>> = {
  'canvas.json': JSON.stringify({
    pages: [
      {
        name: 'Screenshots',
        boards: [
          { name: 'Give a class', file: 'store/give.html', width: 440, height: 956 },
          { name: 'Pick the class', file: 'store/pick.html', width: 440, height: 956 },
          { name: 'Sent', file: 'store/sent.html', width: 440, height: 956 },
        ],
      },
      { name: 'Marks', boards: [{ name: 'Mark', file: 'marks/mark.svg', width: 512, height: 512 }] },
    ],
  }),
  'kiln.css': BOARD_CSS,
  'store/give.html': board(
    `<h1 data-part="title">Give someone a class</h1><div class="card" data-part="card"><h2>An evening on the wheel</h2>For Ana, from Sam.</div>${AMOUNTS}<button class="go" data-part="go">Send the gift</button>${band(STORE_BANDS.give)}`,
    true,
  ),
  'store/pick.html': board(
    `<h1 data-part="title">Pick the class</h1>${CLASSES}<button class="go" data-part="go">Send the gift</button>${band(STORE_BANDS.pick)}`,
    true,
  ),
  'store/sent.html': board(
    `<div class="receipt"><h1>Your gift is on its way</h1><p>We emailed Ana a card with a link to pick her date.</p></div>${band(STORE_BANDS.sent)}`,
    true,
  ),
  'marks/mark.svg': STORE_MARK,
}

const tall = (title: string) =>
  board(
    `<h1 data-part="title">${title}</h1><p><a href="https://example.com/terms" data-part="terms">How gifts work</a></p><input aria-label="Name" data-part="name">${AMOUNTS}${CLASSES}${CLASSES}${CLASSES}<button class="go" data-part="go">Send the gift</button>`,
  )
const CANVAS_TALL: Readonly<Record<string, string | Uint8Array>> = {
  'canvas.json': JSON.stringify({
    pages: [
      {
        name: 'Screens',
        boards: [
          { name: 'Choose', file: 'screens/choose.html', width: 1440, height: 1800 },
          { name: 'Pay', file: 'screens/pay.html', width: 1440, height: 1800 },
          { name: 'Sent', file: 'screens/sent.png', width: 1440, height: 1800 },
        ],
      },
    ],
  }),
  'kiln.css': BOARD_CSS,
  'screens/choose.html': tall('Choose the gift'),
  'screens/pay.html': tall('Pay for it'),
  'screens/sent.png': Buffer.from(SCREENSHOT_PNG, 'base64'),
}

const CANVAS_PAGE_CSS = `body { margin: 0; min-height: 100vh; display: grid; place-items: center; background: #f4f2ec; color: #141417; font: 14px/1.45 Inter, -apple-system, system-ui, sans-serif }
.card { width: 320px; padding: 28px; border-radius: 14px; background: #fff; box-shadow: 0 1px 2px rgba(60,50,30,.06), 0 10px 24px -12px rgba(60,50,30,.14) }
h1 { margin: 0 0 4px; font-size: 18px } p { margin: 0 0 18px; color: #63636b }
label { display: flex; flex-direction: column; gap: 6px; font-size: 12.5px; color: #45454c }
input { box-sizing: border-box; width: 100%; padding: 9px 11px; border: 1px solid #85858b; border-radius: 8px; font: inherit; margin-bottom: 10px }
button { width: 100%; padding: 9px; border: 0; border-radius: 8px; background: #141417; color: #fff; font: inherit; font-weight: 600 }
.or { margin: 12px 0; text-align: center; font-size: 12px }
.provider { background: #fff; color: #141417; box-shadow: inset 0 0 0 1px rgba(20,20,28,.18) }
`
