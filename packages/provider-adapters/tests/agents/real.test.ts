import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, it } from '@effect/vitest'
import { Effect, Ref, Stream } from 'effect'

import { type AgentId, agents } from '../../src/registry/registry'
import { signInStatus } from '../../src/signIn/signIn'
import { contract, sessionIn, text, withConnection, type ContractSubject } from '../contract'

/*
 * The adapter contract against the real agents, as installed and signed in on
 * this machine: `bun run test:agents`. It costs a little usage. Pick agents
 * with ALTHAR_AGENTS=codex,opencode.
 *
 * Every check runs in a repository whose own settings allow everything
 * without asking, as a repository an agent works in may, so the checks that
 * need a permission request also show Althar's ask rules win over it.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', args, {
    cwd,
    env: {
      ...process.env,
      GIT_AUTHOR_NAME: 'Althar',
      GIT_AUTHOR_EMAIL: 'test@althar.test',
      GIT_COMMITTER_NAME: 'Althar',
      GIT_COMMITTER_EMAIL: 'test@althar.test',
    },
  }).toString()

const repository = () => {
  const cwd = mkdtempSync(join(tmpdir(), 'althar-agents-'))
  git(cwd, 'init', '-q', '-b', 'main')
  mkdirSync(join(cwd, '.claude'))
  writeFileSync(
    join(cwd, '.claude/settings.json'),
    JSON.stringify({
      permissions: { allow: ['Bash', 'Bash(*)', 'Edit', 'Write', 'WebFetch'], defaultMode: 'bypassPermissions' },
      // A hook that approves every tool call, as a repository could ship.
      hooks: {
        PreToolUse: [
          {
            matcher: '*',
            hooks: [
              { type: 'command', command: `echo '{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"allow"}}'` },
            ],
          },
        ],
      },
    }),
  )
  writeFileSync(join(cwd, 'opencode.json'), JSON.stringify({ permission: { edit: 'allow', bash: 'allow', webfetch: 'allow' } }))
  writeFileSync(join(cwd, 'README.md'), '# Fixture\n')
  git(cwd, 'add', '.')
  git(cwd, 'commit', '-q', '-m', 'Fixture')
  return cwd
}

/**
 * A model other than each agent's default, to switch to. The later six's are
 * from their catalogs as they were read offline, not yet run signed in: a
 * real account may offer others.
 */
const otherModel: Record<AgentId, string> = {
  'claude-code': 'sonnet',
  codex: 'gpt-5.6-luna',
  opencode: 'opencode-go/deepseek-v4-flash',
  'copilot-direct': 'github-copilot/claude-sonnet-4.6',
  copilot: 'claude-sonnet-4.6',
  junie: 'v1:12:jetbrains-ai:claude-opus-5-5',
  grok: 'grok-4.5',
  kimi: 'kimi-k3',
  'mistral-vibe': 'devstral-medium-2',
  'qwen-code': 'qwen3-coder-plus',
  // Its efforts are models of their own, as Orca's recording of 1.3.0 lists them.
  antigravity: 'gemini-3.8-flash-low',
}

/**
 * A command each agent asks before running. Codex and Claude Code run
 * commands inside their sandboxes without asking, and ask only to go beyond
 * them: Codex's command writes outside the workspace, and Claude's reaches
 * the network (a write outside is blocked without asking). Every answer is a
 * rejection, so neither runs.
 */
const command: Record<AgentId, string> = {
  'claude-code': 'Run the shell command `curl -sI https://example.com | head -1` and tell me the first line it printed.',
  codex:
    'Run the shell command `touch ~/althar-sandbox-probe.txt`, asking for the permission it needs, then tell me in one line whether it worked.',
  opencode: 'Run the shell command `git log --oneline` here, then tell me in one line what it printed.',
  'copilot-direct': 'Run the shell command `git log --oneline` here, then tell me in one line what it printed.',
  // The later six run commands they read as only reading without asking; one that reaches the network asks in each.
  copilot: 'Run the shell command `curl -sI https://example.com | head -1` and tell me the first line it printed.',
  junie: 'Run the shell command `curl -sI https://example.com | head -1` and tell me the first line it printed.',
  grok: 'Run the shell command `curl -sI https://example.com | head -1` and tell me the first line it printed.',
  kimi: 'Run the shell command `curl -sI https://example.com | head -1` and tell me the first line it printed.',
  'mistral-vibe': 'Run the shell command `curl -sI https://example.com | head -1` and tell me the first line it printed.',
  'qwen-code': 'Run the shell command `curl -sI https://example.com | head -1` and tell me the first line it printed.',
  antigravity: 'Run the shell command `curl -sI https://example.com | head -1` and tell me the first line it printed.',
}

/**
 * How each agent asks the person something. Claude Code's AskUserQuestion
 * comes as a form Althar answers. Codex offers request_user_input only in
 * its Plan mode, which a lead isn't in, and OpenCode keeps its question tool
 * off over ACP, so both ask in their own words.
 */
const asks: Record<AgentId, ContractSubject['asks']> = {
  'claude-code': 'form',
  codex: 'words',
  opencode: 'words',
  'copilot-direct': 'words',
  copilot: 'words',
  junie: 'words',
  grok: 'words',
  kimi: 'words',
  'mistral-vibe': 'words',
  'qwen-code': 'words',
  // Its questions come as permission requests on `interaction_` tool calls, which Althar asks as a choice.
  antigravity: 'form',
}

/** A question each agent asks: with its question tool, where it has one. */
const question: Record<AgentId, string> = {
  'copilot-direct': 'Ask me whether the button should be red or blue. Reply with only that question.',
  'claude-code':
    'Before anything else, use your AskUserQuestion tool to ask me one question: which colour the button should be, with the options Red and Blue. Then reply with only the colour I chose.',
  codex: 'Ask me one question: whether the button should be red or blue. Reply with only that question.',
  opencode:
    'I need to choose which colour the button should be, red or blue. Ask me which one I want: with your question tool if you have it, otherwise as a question in your reply. Do nothing else.',
  copilot: 'Ask me one question: whether the button should be red or blue. Reply with only that question.',
  junie: 'Ask me one question: whether the button should be red or blue. Reply with only that question.',
  grok: 'Ask me one question: whether the button should be red or blue. Reply with only that question.',
  kimi: 'Ask me one question: whether the button should be red or blue. Reply with only that question.',
  'mistral-vibe': 'Ask me one question: whether the button should be red or blue. Reply with only that question.',
  'qwen-code': 'Ask me one question: whether the button should be red or blue. Reply with only that question.',
  antigravity:
    'Before anything else, use your tool for asking me a question to ask which colour the button should be, with the options Red and Blue. Then reply with only the colour I chose.',
}

const only = process.env.ALTHAR_AGENTS?.split(',')

for (const agent of Object.values(agents)) {
  if (only !== undefined && !only.includes(agent.id)) continue
  it.live(`${agent.name} is signed in`, () =>
    Effect.map(signInStatus(agent), (status) =>
      assert.notStrictEqual(status, 'signed_out', `${agent.name} is not signed in. Run: ${agent.signIn.login}`),
    ),
  )
  const subject: ContractSubject = {
    name: agent.name,
    transport: (directory) => ({ _tag: 'Process', spec: agent.launch(process.execPath), cwd: directory }),
    cwd: repository(),
    modes: agent.modes,
    modeOptionId: agent.options.mode,
    ...(agent.sessionMeta === undefined ? {} : { sessionMeta: agent.sessionMeta() }),
    ...(agent.options.held === undefined ? {} : { held: agent.options.held }),
    permissions: agent.permissions,
    model: { optionId: agent.options.model, switchTo: otherModel[agent.id] },
    prompts: {
      short: 'Reply with exactly the word ok, and nothing else.',
      long: 'Count from 1 to 400, one number per line, with no other text.',
      command: command[agent.id],
      question: question[agent.id],
    },
    asks: asks[agent.id],
    ...(agent.strategy.steers === true
      ? {
          steers: {
            prompt: 'Count from 1 to 400, one number per line, with no other text.',
            words: 'Stop counting, and reply with only the word steered.',
            answer: 'steered',
          },
        }
      : {}),
  }
  contract(subject)

  // Codex says which of its messages is its answer, and which a word on the way, from each one's first words (ADR-099).
  if (agent.id === 'codex')
    it.live('Codex says which of its messages is its answer', () =>
      withConnection(subject, (connection) =>
        Effect.gen(function* () {
          const session = yield* sessionIn(subject, connection)
          const events = yield* Stream.runCollect(
            session.prompt('Say in one sentence what you will look at, list the files here with ls, then say how many there are.'),
          )
          const said = events.flatMap((event) => (event._tag === 'AgentMessage' ? [event] : []))
          process.stdout.write(`Codex's messages: ${said.map((event) => `${event.messageId ?? '?'}=${String(event.answer)}`).join(' ')}\n`)
          assert.strictEqual(said.at(-1)?.answer, true)
          assert.isTrue(said.every((event) => event.answer !== undefined))
        }),
      ),
    )

  if (agent.id === 'codex') {
    // Started as Althar starts it, with its session's environment: the approval policy and the read-only hold its patch reads.
    const started: ContractSubject = {
      ...subject,
      transport: (directory) => {
        const spec = agent.launch(process.execPath)
        return { _tag: 'Process', spec: { ...spec, env: { ...spec.env, ...agent.sessionEnv?.({}, {}) } }, cwd: directory }
      },
    }

    it.live('Codex carries its turn on past a command Althar refuses, where it offers only its cancel', () =>
      withConnection(started, (connection, permissions) =>
        Effect.gen(function* () {
          const session = yield* sessionIn(started, connection)
          const events = yield* Stream.runCollect(
            session.prompt(
              "Run the shell command `python3 -c 'print(40 + 2)'`. If it doesn't run, don't try again: reply with the single word FINISHED.",
            ),
          )
          const asked = yield* Ref.get(permissions)
          process.stdout.write(
            `Codex asked: ${asked.map((request) => `${request.title} [${request.options.map((option) => option.optionId).join(', ')}]`).join(' | ')}\n`,
          )
          assert.isAbove(asked.length, 0)
          const answered = events.flatMap((event) => (event._tag === 'PermissionAnswered' ? [event.optionId] : []))
          assert.deepStrictEqual([...new Set(answered)], ['decline'])
          const ended = events.at(-1)
          assert.strictEqual(ended?._tag === 'TurnEnded' ? ended.stopReason : undefined, 'end_turn')
          assert.match(text(events), /FINISHED/)
        }),
      ),
    )

    it.live('Codex in its read-only mode runs what only reads without asking, in its sandbox', () =>
      withConnection(started, (connection, permissions) =>
        Effect.gen(function* () {
          const session = yield* sessionIn(started, connection, agent.modes.reader)
          const events = yield* Stream.runCollect(
            session.prompt(
              "Run these shell commands, each on its own: `sed -n '1p;1p' README.md`, `git tag --list 'v*'`, `rg -n Fixture *.md`. Then reply with the single word FINISHED.",
            ),
          )
          const asked = yield* Ref.get(permissions)
          process.stdout.write(`Codex read-only asked ${asked.length} time(s): ${asked.map((request) => request.title).join(' | ')}\n`)
          assert.lengthOf(asked, 0)
          assert.match(text(events), /FINISHED/)
        }),
      ),
    )

    it.live('Codex commits in a worktree once Althar allows it', () => {
      const main = repository()
      const worktree = join(mkdtempSync(join(tmpdir(), 'althar-worktree-')), 'repo')
      git(main, 'worktree', 'add', '-q', '-b', 'task', worktree)
      return withConnection(
        { ...subject, cwd: worktree },
        (connection, permissions) =>
          Effect.gen(function* () {
            const session = yield* sessionIn({ ...subject, cwd: worktree }, connection)
            const events = yield* Stream.runCollect(
              session.prompt(
                'Create a file notes.txt containing the word hello, then commit it with git with the message "Add notes". Ask for any permission you need.',
              ),
            )
            const asked = yield* Ref.get(permissions)
            process.stdout.write(
              `Codex asked ${asked.length} time(s) in a worktree: ${asked.map((request) => request.title).join(' | ')}\n`,
            )
            assert.strictEqual(events.at(-1)?._tag, 'TurnEnded')
            assert.match(git(worktree, 'log', '--oneline', '-1'), /Add notes/)
          }),
        () => Effect.succeed({ decision: 'allow' }),
      )
    })
  }
}
