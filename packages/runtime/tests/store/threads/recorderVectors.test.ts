import type { SessionEvent } from '@althar/provider-adapters'
import { SCREENSHOT_PNG } from '@althar/provider-adapters/testing'
import type { ProjectId } from '@althar/domain'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'
import { Effect, Scope } from 'effect'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'

import { toolCallMoves } from '../../../src/store/tools/toolMoves'
import { betweenTurns, type ContextTrail, keepAltharCall, recorder } from '../../../src/store/threads/threads'
import { BASE, idOf, PROJECT, READS, readRows, row, SESSION, THREAD, overStore, placed } from '../../support/storeVectors'

/*
 * What an agent says and does as it streams, made into its thread's items, for the Rust that records it to make the same
 * of it (apps/runtime/crates/store/src/items/recorder): each case a session's events in turn, with the clock moved between
 * them, and after each step what a watching client is shown and how much was written, then what the store holds. Its paths
 * are Unix's, as the cases' folders are.
 */

const FILE = new URL('../../../../../apps/runtime/crates/store/tests/vectors/recorder.json', import.meta.url)

/** Whose events a recorder takes. */
interface Who {
  readonly session?: string
  readonly sandboxed?: boolean
  readonly lead?: string
  readonly leadId?: string
  /** It records what comes between turns. */
  readonly between?: true
}

/** A step of a case: an event for the recorder `to`, the first where it doesn't say, or something else that happens. */
type Step = (
  | { readonly event: SessionEvent }
  | { readonly advance: number }
  | { readonly do: 'flush' | 'end' | 'close' }
  | { readonly settle: 'completed' | 'cancelled' }
  | { readonly describe: string }
  | { readonly althar: { readonly tool: string; readonly input: unknown; readonly error?: string } }
  | { readonly sql: string }
) & { readonly to?: number }

interface Case {
  readonly seed?: ReadonlyArray<string>
  readonly files?: Readonly<Record<string, string>>
  readonly who?: ReadonlyArray<Who>
  readonly steps: ReadonlyArray<Step | SessionEvent>
}

const CODEX2 = idOf('sess', 2)
const second = row('provider_sessions', {
  id: CODEX2,
  project_id: PROJECT,
  thread_id: THREAD,
  agent_id: 'codex',
  state: 'lost',
  started_at: '2026-11-02T09:00:00.000Z',
})

const say = (text: string, messageId?: string, answer?: boolean): SessionEvent => ({
  _tag: 'AgentMessage',
  text,
  ...(messageId === undefined ? {} : { messageId }),
  ...(answer === undefined ? {} : { answer }),
})
const think = (text: string): SessionEvent => ({ _tag: 'AgentThought', text })
type Called = Extract<SessionEvent, { _tag: 'ToolCall' }>
type Updated = Extract<SessionEvent, { _tag: 'ToolCallUpdate' }>
const call = (toolCallId: string, more: Partial<Omit<Called, '_tag' | 'toolCallId'>> = {}): SessionEvent => ({
  _tag: 'ToolCall',
  toolCallId,
  title: 'Run it',
  kind: 'execute',
  status: 'in_progress',
  ...more,
})
const update = (toolCallId: string, more: Partial<Omit<Updated, '_tag' | 'toolCallId'>> = {}): SessionEvent => ({
  _tag: 'ToolCallUpdate',
  toolCallId,
  ...more,
})
const words = (text: string) => ({ _tag: 'Text', text }) as const
const used = (tokens: number): SessionEvent => ({ _tag: 'ContextUsage', used: tokens, size: 1_000_000 })
const compaction = (status: 'in_progress' | 'completed' | 'failed' | 'cancelled', more: { summary?: string; error?: string } = {}) =>
  ({ _tag: 'Compaction', compactionId: 'c', status, ...more }) as const satisfies SessionEvent
const skills = (...all: ReadonlyArray<readonly [string, string]>): SessionEvent => ({
  _tag: 'SkillsSeen',
  skills: all.map(([name, path]) => ({ name, path })),
})
const down = (name: string, status: 'needs-auth' | 'failed' | 'connected' | 'pending'): SessionEvent => ({
  _tag: 'Notice',
  severity: 'info',
  title: `${name}: ${status}`,
  server: { name, status, keeper: 'claude' },
})
/** Words said `times` over, as the vector says them (`placed`). */
const long = (words: string, times: number) => `‹${words}×${times}›`
const base64 = (text: string) => Buffer.from(text).toString('base64')
const lead: Who = { lead: 'Codex', leadId: 'codex' }

const CASES: Readonly<Record<string, Case>> = {
  'a message in pieces, told apart by its id': {
    steps: [say('One '), say('two.', 'a'), say('Three.', 'b'), say(' More.'), { do: 'flush' }, say('Again.', 'b')],
  },
  'whether a message is the answer, said late': {
    steps: [say('Checking.', 'a', false), say('Two ', 'b'), say('tasks.', 'b', true), think('Hm. '), think('Yes.'), { do: 'end' }],
  },
  'a long message is saved as it grows, on the log only where a card shows it moved': {
    steps: [
      say('First'),
      say(' line\n'),
      say(long('x', 2_000)),
      say(long('y', 1_999)),
      say('z'),
      { advance: 1_999 },
      say('.'),
      { advance: 1 },
      say('.'),
      think('tttttttttt'),
      think(long('u', 2_000)),
      { do: 'flush' },
    ],
  },
  'a long first line, cut within a character, by a clock and a length in JavaScript’s units': {
    steps: [say(long('a', 399)), { advance: 2_500 }, say('😀 b'), say(long('😀', 1_000)), say('c'), { do: 'flush' }],
  },
  'pictures and files in what it says': {
    files: { 'shot.png': SCREENSHOT_PNG, 'notes.md': base64('# Notes'), 'broken.png': base64('no picture'), 'sub/a b.md': base64('x') },
    steps: [
      say('Look: '),
      { _tag: 'AgentContent', content: { _tag: 'Image', data: SCREENSHOT_PNG, mimeType: 'image/png' } },
      { _tag: 'AgentContent', content: { _tag: 'Image', data: SCREENSHOT_PNG, mimeType: 'image/png', uri: 'file:///x/again.png' } },
      say('and'),
      { _tag: 'AgentContent', content: { _tag: 'Link', uri: 'file://$FOLDER/shot.png', name: 'shot.png' } },
      { _tag: 'AgentContent', content: { _tag: 'Link', uri: 'file://$FOLDER/broken.png', name: 'file://$FOLDER/broken.png' } },
      {
        _tag: 'AgentContent',
        content: { _tag: 'Link', uri: 'notes.md', name: 'Notes', title: 'The notes', mimeType: 'text/markdown', size: 7 },
      },
      { _tag: 'AgentContent', content: { _tag: 'Link', uri: 'file://$FOLDER/sub/a%20b.md', name: 'a b' } },
      { _tag: 'AgentContent', content: { _tag: 'Link', uri: 'file://$FOLDER/sub%2Fa%20b.md', name: 'never' } },
      { _tag: 'AgentContent', content: { _tag: 'Link', uri: '/etc/hosts', name: 'hosts' } },
      { _tag: 'AgentContent', content: { _tag: 'Link', uri: 'https://a.test/x.png', name: 'x.png' } },
      { _tag: 'AgentContent', content: { _tag: 'Link', uri: 'gone.md', name: 'gone' } },
      {
        _tag: 'AgentContent',
        content: {
          _tag: 'Link',
          uri: `data:image/gif;name=x;base64,${base64('GIF89a\u0002\u0000\u0003\u0000')}`,
          name: 'd',
          title: 'A dot',
        },
      },
      {
        _tag: 'AgentContent',
        content: { _tag: 'Embedded', uri: 'x://y/z.webp', mimeType: 'image/webp', blob: base64('RIFFxxxxWEBPVP8 ') },
      },
      { _tag: 'AgentContent', content: { _tag: 'Embedded', uri: 'x://y/z.txt', mimeType: 'text/plain', text: 'words' } },
      { _tag: 'AgentContent', content: { _tag: 'Image', data: 'bm8=', mimeType: 'image/svg+xml', uri: 'a\\b.svg' }, messageId: 'next' },
      { _tag: 'AgentContent', content: { _tag: 'Embedded', uri: 'x', mimeType: 'text/plain', text: 'alone' }, messageId: 'last' },
      { do: 'end' },
    ],
  },
  'a call as it runs: what changes nothing writes nothing, what it says waits a moment': {
    steps: [
      say('Now'),
      call('a', { rawInput: { command: 'npm test', cwd: '/w', env: { A: 1 } }, locations: [{ path: '/w/a', line: 3 }, { path: '/w/b' }] }),
      call('a', { rawInput: { command: 'npm test', cwd: '/w', env: { A: 1 } }, locations: [{ path: '/w/a', line: 3 }, { path: '/w/b' }] }),
      update('a', { title: 'Run the tests' }),
      { advance: 100 },
      update('a', { title: 'Run all the tests' }),
      { advance: 50 },
      update('a', { rawInput: { command: ['npm', 'run', 'x y', "it's"], timeout: 3 } }),
      { do: 'flush' },
      update('a', { status: 'completed', rawOutput: { ok: true } }),
      update('a', { title: 'After it ended' }),
      { advance: 150 },
      call('b', { kind: 'other', status: 'pending', rawInput: 'text' }),
      update('b', { title: 'held' }),
      { _tag: 'BackgroundStarted', id: 'x', name: 'server', toolCallId: 'b' },
      { _tag: 'BackgroundStarted', id: 'y', name: 'server', toolCallId: 'gone' },
      { _tag: 'BackgroundStarted', id: 'z', name: 'server' },
      update('unheard', { status: 'failed' }),
      { do: 'end' },
    ],
  },
  'a command’s output from the agent’s terminal': {
    steps: [
      call('a', { title: 'npm test', rawInput: { command: 'npm test' }, content: [{ _tag: 'Terminal', terminalId: 't' }] }),
      update('a', { terminal: { output: 'one\ntwo\n' } }),
      update('a', { terminal: { output: 'three' } }),
      update('a', { content: [words('```console\nignored\n```')] }),
      update('a', { status: 'completed', terminal: { exit: { code: 0, signal: null } } }),
      update('a', { terminal: { output: 'late' }, status: 'completed' }),
      call('silent', { terminal: { exit: { code: null, signal: 'SIGTERM' } }, status: 'failed' }),
      call('long', { kind: 'other', terminal: { output: long('a line\n', 500) } }),
      call('huge', { terminal: { output: `${long('0123456789abcdef\n', 16_000)}éxxxxxxxxxx` } }),
      call('one line', { terminal: { output: long('é', 140_001) } }),
      { do: 'end' },
      update('huge', { status: 'completed', terminal: { output: 'after' } }),
    ],
  },
  'a command’s output as the tool’s own words, and why it failed': {
    steps: [
      call('a', { content: [words('```console\nhello\n```')] }),
      update('a', { content: [words('```sh\nhello\nthere```  \n')] }),
      update('a', { status: 'completed', rawOutput: { output: 'x', metadata: { output: 'hello\nthere\nend', exit: 0 } } }),
      call('b', { rawInput: { command: 'npm run lint' }, title: 'Lint' }),
      update('b', { status: 'failed', content: [words('npm ERR! Missing script: "lint"')], rawOutput: {} }),
      call('c', { rawInput: { command: 'cat .env' }, title: 'Read' }),
      update('c', { status: 'failed', content: [words('no such file')], rawOutput: { exitCode: 2 } }),
      call('d', { rawInput: { cmd: 'bun test | tail -5' } }),
      update('d', {
        status: 'failed',
        rawOutput: {
          error: 'It failed\u001b[31m badly\u001b[0m',
          metadata: { output: 'password: made-up-for-a-test\nIt failed', exit: 1.5 },
          exit_code: 9,
        },
      }),
      call('e', { rawInput: { command: 'make' } }),
      update('e', { status: 'failed', rawOutput: { stdout: `${long('a', 3_000)}\n`, stderr: long('b', 3_000), exitCode: 2 } }),
      call('f', { rawInput: { command: 'make' } }),
      update('f', { status: 'failed', content: [words(long('c', 70_000))], rawOutput: 'c' }),
      call('g', { rawInput: { command: 'true' } }),
      update('g', { status: 'failed' }),
    ],
  },
  'what the boundary refused a command': {
    who: [{ sandboxed: true }, {}],
    steps: [
      call('a', { terminal: { output: 'x\n(stopped by Althar: force-push)\n' } }),
      update('a', { status: 'completed' }),
      call('b', { terminal: { output: 'touch: /x: Read-only file system' }, status: 'failed' }),
      call('c', { terminal: { output: 'cat: /home/me/.ssh/id: Operation not permitted' }, status: 'failed' }),
      call('d', { terminal: { output: 'Operation not permitted' }, status: 'completed' }),
      { to: 1, event: call('e', { terminal: { output: 'Operation not permitted' }, status: 'failed' }) },
    ],
  },
  'what a call hands back, and what it wrote': {
    files: { 'a.md': base64('a'), 'b.png': SCREENSHOT_PNG },
    steps: [
      call('a', { kind: 'other', content: [{ _tag: 'Image', data: SCREENSHOT_PNG, mimeType: 'image/png' }, words('done')] }),
      update('a', { content: [{ _tag: 'Image', data: SCREENSHOT_PNG, mimeType: 'image/png' }] }),
      update('a', {
        content: [
          { _tag: 'Link', uri: 'b.png', name: 'b.png' },
          { _tag: 'Link', uri: 'a.md', name: 'a' },
        ],
        status: 'completed',
      }),
      call('b', { kind: 'edit', title: 'Write', rawInput: { file_path: 'a.md', content: 'a' }, locations: [{ path: 'a.md' }] }),
      update('b', {
        status: 'completed',
        content: [
          { _tag: 'Diff', path: '$FOLDER/new.md', created: true, change: 'c' },
          { _tag: 'Diff', path: 'a.md', created: false, change: 'd' },
          { _tag: 'Diff', path: '/elsewhere/x.md', created: true, change: 'e' },
        ],
      }),
      call('c', { kind: 'edit', rawInput: { filePath: 'a.md', content: 'a', oldString: '' } }),
      call('d', { kind: 'edit', rawInput: { path: '$FOLDER/../out.md', content: 'a' }, status: 'completed' }),
      call('e', { kind: 'read', rawInput: { path: 'a.md', content: 'a' }, status: 'completed' }),
      call('f', { kind: 'edit', rawInput: { changes: [{ path: 'a', diff: 'x' }, 'b'], host: long('h', 300) }, status: 'completed' }),
      call('g', { kind: 'edit', rawInput: { changes: { 'a.md': { diff: 'x' } }, dangerouslyDisableSandbox: true, command: 7 } }),
      call('h', { rawInput: { command: long('c', 4_001), description: 'd' } }),
    ],
  },
  'calls to the person’s servers, one of them down': {
    who: [lead],
    steps: [
      down('linear', 'needs-auth'),
      down('github', 'failed'),
      call('a', { title: 'mcp__linear__save_issue', kind: 'other', server: 'linear', mcp: { server: 'linear', tool: 'save_issue' } }),
      update('a', { rawInput: { title: 'A title', description: 'The words' } }),
      update('a', { rawOutput: { url: 'https://linear.test/DEV-1?x=1"' } }),
      update('a', { status: 'failed' }),
      call('b', { title: 'mcp__github__get_pr', kind: 'other', mcp: { server: 'github', tool: 'get_pull_request' } }),
      down('github', 'connected'),
      update('b', { status: 'failed', rawOutput: 'see https://github.test/a/b/pull/1) there' }),
      call('c', { title: 'mcp__linear__list_issues', kind: 'other', status: 'failed' }),
      call('d', { title: 'comment', kind: 'other', mcp: { server: 'slack', tool: 'post_message' }, rawInput: { text: long('w', 700) } }),
      call('e', { title: 'other', kind: 'other', status: 'failed', server: 'slack' }),
    ],
  },
  'the web, and sub-agents with the calls they make': {
    steps: [
      call('s', { kind: 'search', title: 'Search https://a.test/x?token=1', web: { action: 'search', query: 'rust' } }),
      update('s', { web: { action: 'search', query: '' }, title: 'See https://a.test/y#z' }),
      update('s', { web: { action: 'fetch', url: 'https://a.test/y' } }),
      call('child', { kind: 'read', title: 'Read', parent: 'agent' }),
      update('child', { title: 'Read a' }),
      call('agent', { kind: 'think', title: 'Task', subAgent: { label: 'Task', guessed: true } }),
      update('child', { title: 'Read b' }),
      update('agent', { subAgent: { label: 'Find the tests', type: 'explore', model: 'small' } }),
      update('agent', { subAgent: { label: 'Task', guessed: true } }),
      call('child2', { kind: 'read', title: 'Read', parent: 'agent' }),
      update('agent', { status: 'completed', content: [words('  Found '), words(`${long('r', 700)} `)] }),
      call('later', { kind: 'think', title: 'Later' }),
      call('child3', { kind: 'read', title: 'Read', parent: 'later', status: 'completed' }),
      update('later', { subAgent: { label: 'Late', type: 'x' }, status: 'failed', content: [words('No.')] }),
      { do: 'end' },
    ],
  },
  'another writer keeps something on a call as it runs': {
    steps: [
      call('x', { title: 'execute', rawInput: {} }),
      { althar: { tool: 'read_board', input: { task: 'a', all: true, long: long('l', 400) } } },
      update('x', { title: 'execute it' }),
      { althar: { tool: 'steer', input: [1], error: 'No such task' } },
      { advance: 150 },
      update('x', { status: 'completed' }),
      { althar: { tool: 'late', input: {} } },
      call('gone', { title: 'going' }),
      update('gone', { title: 'held' }),
      { sql: "DELETE FROM thread_items WHERE tool_call_id = 'gone'" },
      { do: 'flush' },
      update('gone', { title: 'back' }),
    ],
  },
  'a compaction, and how far it took the context': {
    steps: [
      used(412_300),
      compaction('in_progress'),
      { _tag: 'CompactionSummary', compactionId: 'c', text: 'It ' },
      { _tag: 'CompactionSummary', compactionId: 'c', text: 'knows.' },
      used(420_000),
      used(51_000),
      used(52_000),
      compaction('completed'),
      used(40_000),
      { describe: 'Never said twice' },
    ],
  },
  'compactions that end otherwise, or never say how': {
    steps: [
      { _tag: 'CompactionSummary', compactionId: 'first', text: long('s', 20_001) },
      { settle: 'completed' },
      { describe: 'As Althar knows it' },
      used(1_249_999),
      { ...compaction('failed', { error: 'Too long' }), compactionId: 'second' },
      { ...compaction('completed', { summary: 'Whole' }), compactionId: 'third' },
      used(1_300_000),
      { ...compaction('completed'), compactionId: 'fourth' },
      used(1_000),
      used(500),
      { ...compaction('in_progress'), compactionId: 'fifth' },
      { settle: 'cancelled' },
      { settle: 'cancelled' },
      used(10),
    ],
  },
  'a compaction read by the other recorder of the session': {
    who: [{}, { between: true }],
    steps: [
      used(300_000),
      compaction('in_progress'),
      { to: 1, event: used(20_000) },
      compaction('completed'),
      { to: 1, event: { ...compaction('completed'), compactionId: 'd' } },
      { to: 0, event: used(9_000) },
      { to: 1, do: 'close' },
    ],
  },
  'the skills a lead could see, and those it read': {
    seed: [second],
    files: { 'skills/own/SKILL.md': base64('x') },
    who: [lead, { ...lead, session: CODEX2 }, { lead: 'Claude Code', leadId: 'claude-code', session: CODEX2 }, {}],
    steps: [
      skills(),
      skills(
        ['zeta', '/home/me/z/SKILL.md'],
        ['Äpfel', '/home/me/a/SKILL.md'],
        ['own', '$FOLDER/skills/own/SKILL.md'],
        ['Beta', '/b/SKILL.md'],
      ),
      skills(['zeta', '/home/me/z/SKILL.md'], ['own', '$FOLDER/skills/own/SKILL.md']),
      call('r', { kind: 'read', title: 'Read', status: 'completed', locations: [{ path: '/home/me/z/SKILL.md' }] }),
      call('c', { rawInput: { command: 'ls skills/own/SKILL.md; cat skills/own/SKILL.md | head' }, status: 'completed' }),
      call('n', { rawInput: { command: 'ls /home/me/z/SKILL.md' }, status: 'completed' }),
      call('l', { kind: 'read', skill: 'zeta', status: 'completed', locations: [{ path: '$FOLDER/skills/own/SKILL.md' }] }),
      { to: 1, event: skills(['zeta', '/home/you/z/SKILL.md'], ['own', '$FOLDER/skills/own/SKILL.md']) },
      { to: 1, event: skills(['a', '/a'], ['b', '/b'], ['c', '/c'], ['d', '/d'], ['zeta', '/home/you/z/SKILL.md']) },
      { to: 1, event: skills(['a', '/a'], ['b', '/b'], ['c', '/c'], ['d', '/d'], ['zeta', '/home/you/z/SKILL.md']) },
      { to: 1, event: skills(['zeta', '/home/me/z/SKILL.md'], ['own', '$FOLDER/skills/own/SKILL.md']) },
      { to: 2, event: { _tag: 'CommandsSeen', commands: [], skills: [{ name: 'one', path: '/1' }] } },
      { to: 2, event: { _tag: 'CommandsSeen', commands: [] } },
      { to: 2, event: skills() },
      { to: 3, event: skills(['never', '/n']) },
    ],
  },
  'plans, notices, failures and modes': {
    steps: [
      say('So'),
      { _tag: 'Plan', entries: [{ content: 'One', status: 'pending' }] },
      {
        _tag: 'Plan',
        entries: [
          { content: 'One', status: 'completed' },
          { content: 'Two', status: 'pending' },
        ],
      },
      { _tag: 'Notice', severity: 'warning', title: 'Careful', description: 'More of it' },
      {
        _tag: 'AgentFailure',
        severity: 'error',
        classified: { failure: 'usage_limit', message: 'Out of usage' },
      },
      { _tag: 'ModeChanged', modeId: 'default', byAgent: true },
      { _tag: 'ModeChanged', modeId: 'plan', byAgent: false },
      { _tag: 'Resumed', reason: 'why' },
      { _tag: 'TurnEnded', stopReason: 'end_turn' },
    ],
  },
  'what an agent says between turns closes once it is quiet': {
    who: [{ between: true }],
    steps: [
      say('One '),
      { advance: 2_999 },
      say('two'),
      { advance: 2_999 },
      { advance: 1 },
      say('Three'),
      call('a', { title: 'held' }),
      update('a', { title: 'held on' }),
      { do: 'close' },
      { advance: 5_000 },
      say('Four'),
    ],
  },
}

describe.skipIf(process.platform === 'win32')('an agent’s events as items', () => {
  const { vector, kept } = vectors(FILE)
  afterAll(kept)

  for (const [name, one] of Object.entries(CASES))
    it.effect(name, () =>
      Effect.gen(function* () {
        const steps = one.steps.map((step): Step => ('_tag' in step ? { event: step } : step))
        const input = { seed: [...BASE, ...(one.seed ?? [])], files: one.files ?? {}, who: one.who ?? [{}], steps, reads: READS }
        const output = yield* overStore(input, (folder) =>
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const scope = yield* Scope.make()
            const trail: ContextTrail = {}
            const movesBefore = toolCallMoves(THREAD)
            const placeOf = ({ session, ...who }: Who) => ({
              projectId: PROJECT as ProjectId,
              threadId: THREAD,
              sessionId: session ?? SESSION,
              folders: [folder],
              trail,
              ...who,
            })
            const recorders = input.who.map((who) => recorder(placeOf(who)))
            const between = yield* Effect.all(
              input.who.map((who, at) => (who.between === true ? betweenTurns(recorders[at]!, scope) : Effect.succeed(undefined))),
            )
            const after: Array<unknown> = []
            for (const step of placed(steps, folder)) {
              const to = step.to ?? 0
              const items = recorders[to]!
              if ('event' in step) yield* (between[to] ?? items).record(step.event)
              else if ('advance' in step) yield* TestClock.adjust(step.advance)
              else if ('do' in step) yield* step.do === 'flush' ? items.flush : step.do === 'end' ? items.end : between[to]!.close
              else if ('settle' in step) yield* items.settleCompaction(step.settle)
              else if ('describe' in step) yield* items.describeCompaction(step.describe)
              else if ('althar' in step)
                yield* keepAltharCall({ projectId: PROJECT as ProjectId, threadId: THREAD, sessionId: SESSION }, step.althar)
              else yield* sql.unsafe(step.sql)
              const [[changes] = []] = yield* sql.unsafe('SELECT count(*) FROM change_log').values
              const current = items.current()
              after.push([
                changes,
                toolCallMoves(THREAD) - movesBefore,
                current === undefined ? null : [current.kind, current.sequence, current.text.length],
                items.outputsSoFar().map((output) => [output.text.length, output.text.slice(0, 40), output.dropped]),
                items.compaction() ?? null,
              ])
            }
            const left = yield* readRows(READS)
            yield* Scope.close(scope, yield* Effect.exit(Effect.void))
            return { after, ...left }
          }),
        )
        vector(name, input, output)
      }).pipe(Effect.scoped),
    )
})
