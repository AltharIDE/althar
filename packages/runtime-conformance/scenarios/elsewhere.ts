import type { Scenario, Step } from '../src/index'

const lines = (...records: ReadonlyArray<unknown>) => records.map((one) => `${JSON.stringify(one)}\n`).join('')

/** A conversation of Claude Code's had in a folder: what the person asked, and what it answered. */
const claude = (cwd: string, asked: string, ...more: ReadonlyArray<unknown>) =>
  lines(
    { type: 'user', isMeta: true, cwd, message: { role: 'user', content: 'A note of its own' } },
    { type: 'user', cwd, gitBranch: 'main', timestamp: '2026-11-10T09:00:01.000Z', message: { role: 'user', content: asked } },
    {
      type: 'assistant',
      timestamp: '2026-11-10T09:00:06.000Z',
      message: { id: 'msg_1', content: [{ type: 'text', text: 'Looking at the test first.' }] },
    },
    {
      type: 'assistant',
      timestamp: '2026-11-10T09:00:07.000Z',
      message: { id: 'msg_1', content: [{ type: 'tool_use', id: 't1', name: 'Bash', input: { command: 'ls' } }] },
    },
    { type: 'user', timestamp: '2026-11-10T09:00:08.000Z', message: { content: [{ type: 'tool_result', content: 'README.md' }] } },
    {
      type: 'assistant',
      timestamp: '2026-11-10T09:00:10.000Z',
      message: { id: 'msg_2', content: [{ type: 'text', text: 'It rounds too early. Fixed.' }] },
    },
    ...more,
  )

const APP = '<run>/folders/app'
const LIMA = '<run>/home/conductor/workspaces/app/lima'
const ORCA = '<run>/home/orca/workspaces/app/fix-login'

const q = (value: unknown) => `'${JSON.stringify(value).replaceAll("'", "''")}'`

/** The person's home as other tools leave it: Claude Code's and Codex's conversations, and what Orca and Codex record. */
const HOME = {
  files: {
    '.claude/projects/<run->-folders-app/root.jsonl': claude(APP, 'Why does the gyroscope fixture fail on CI?', {
      type: 'ai-title',
      aiTitle: 'Gyroscope fixture failing on CI',
    }),
    '.claude/projects/<run->-folders-app/silent.jsonl': lines({ type: 'user', isMeta: true, cwd: APP, message: { content: 'x' } }),
    '.claude/projects/<run->-folders-app/went-on.jsonl': claude(APP, 'An old start', { type: 'continued-in' }),
    '.claude/projects/<run->-folders-app-2/other.jsonl': claude(`${APP}-2`, 'Not this repository'),
    '.claude/projects/<run->-home-conductor-workspaces-app-lima/lima.jsonl': claude(LIMA, 'Add the lima export', {
      type: 'custom-title',
      customTitle: 'Lima export',
    }),
    '.codex/compass.jsonl': lines(
      { type: 'session_meta', timestamp: '2026-11-12T10:00:00.000Z', payload: { id: 'compass', cwd: APP, source: 'cli' } },
      {
        type: 'event_msg',
        timestamp: '2026-11-12T10:00:01.000Z',
        payload: { type: 'user_message', message: 'Rename the meridian module' },
      },
      { type: 'event_msg', timestamp: '2026-11-12T10:00:09.000Z', payload: { type: 'agent_message', message: 'Renamed it.' } },
    ),
    '.codex/session_index.jsonl': lines({ id: 'compass', thread_name: 'Rename to compass' }),
  },
  databases: {
    '.codex/state_5.sqlite': [
      'CREATE TABLE threads (id TEXT, rollout_path TEXT, created_at INTEGER, updated_at INTEGER, source TEXT, cwd TEXT, title TEXT, archived INTEGER, git_branch TEXT, first_user_message TEXT)',
      `INSERT INTO threads VALUES ('compass', '<run>/home/.codex/compass.jsonl', 1794477600, 1794477609, 'cli', '${APP}', '', 0, 'main', 'Rename the meridian module')`,
      `INSERT INTO threads VALUES ('gone', '<run>/home/.codex/gone.jsonl', 1794477600, 1794477609, 'cli', '${APP}', 'Its file gone', 0, 'main', 'x')`,
    ],
    '.config/orca/profiles/local-default/profile-state.db': [
      'CREATE TABLE profile_state_documents (domain TEXT, payload TEXT, revision INTEGER)',
      `INSERT INTO profile_state_documents VALUES ('worktreeMeta', ${q({
        [`repo::${ORCA}`]: {
          displayName: 'Flaky login test',
          comment: 'Fix the flaky login test',
          linkedPR: { number: 91, url: 'https://github.test/kestrel/api/pull/91' },
          orcaCreatedAt: 1_794_000_000_000,
        },
      })}, 1)`,
    ],
  },
} as const

const folders = {
  app: {
    git: 'committed',
    files: {
      'README.md': '# app\n',
      '.env': 'KEY=1\n',
      '.worktreeinclude': '.env\n.env.*\n# ours\n',
      'conductor.json': '{"scripts":{"setup":"cp \\"$CONDUCTOR_ROOT_PATH/.env\\" .env && bun install"}}',
      'orca.yaml': 'scripts:\n  setup: |\n    pnpm install\n    pnpm build\n',
    },
  },
  '~': HOME,
} as const

const inApp = (...args: ReadonlyArray<string>) => ({ git: ['-c', 'core.hooksPath=/dev/null', ...args], at: '$made.app' }) as const

/** Worktrees of the project's repository, by Conductor, Orca, Codex and the person's own hand, and one gone since. */
const worktrees: Step = {
  byHand: [
    inApp('worktree', 'add', '-q', '-b', 'feature/lima', '$made.~/conductor/workspaces/app/lima'),
    { write: '$made.~/conductor/workspaces/app/lima/lima.ts', text: 'export const lima = 1\n' },
    { git: ['add', '.'], at: '$made.~/conductor/workspaces/app/lima' },
    { git: ['commit', '-q', '-m', 'Lima'], at: '$made.~/conductor/workspaces/app/lima' },
    { write: '$made.~/conductor/workspaces/app/lima/notes.md', text: 'not committed\n' },
    inApp('worktree', 'add', '-q', '-b', 'fix/login', '$made.~/orca/workspaces/app/fix-login'),
    inApp('worktree', 'add', '-q', '--detach', '$made.~/.codex/worktrees/ab12/app'),
    inApp('worktree', 'add', '-q', '-b', 'review/pr-812', '$made.~/reviews/app-812'),
    // One of Codex's kept elsewhere, told by what it leaves in git's own folder for it.
    inApp('worktree', 'add', '-q', '-b', 'codex/nine', '$made.~/reviews/app-9'),
    { write: '$made.app/.git/worktrees/app-9/codex-thread.json', text: '{"version":1,"ownerThreadId":"nine"}' },
    inApp('worktree', 'add', '-q', '-b', 'feature/oslo', '$made.~/conductor/workspaces/app/oslo'),
    { erase: '$made.~/conductor/workspaces/app/oslo' },
  ],
}

const opens: ReadonlyArray<Step> = [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.app' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
]
const looks: Step = { call: 'LookElsewhere', with: { projectId: '$project.id' }, keep: 'found' }

interface Picks {
  readonly worktrees?: ReadonlyArray<string>
  readonly setups?: ReadonlyArray<string>
  readonly conversations?: ReadonlyArray<string>
}
const brings = (picks: Picks) =>
  ({
    call: 'BringIn',
    with: {
      projectId: '$project.id',
      worktrees: [],
      setups: [],
      conversations: [],
      steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
      ...picks,
    },
  }) as const

/** The processes this computer lists, from 411 on, by a `ps` of the scenario's own. */
const running = (...args: ReadonlyArray<string>): Step => ({
  byHand: [{ write: '$made.~/bin/ps', text: ['#!/bin/sh', ...args.map((one, at) => `echo '${411 + at} ${one}'`), ''].join('\n') }],
})
const says = (threadId: `$${string}`) =>
  ({ call: 'Send', with: { threadId, body: 'Is it fixed now?', disposition: 'after_current' } }) as const

/** What other tools left for a project, found where each keeps it, and what the person picks of it brought in. */
export const elsewhere: ReadonlyArray<Scenario> = [
  {
    name: 'what other tools left, found for a folder before its project and for the project, and brought in once however often',
    seed: 'opened',
    folders,
    steps: [
      worktrees,
      { call: 'GrantWorkspaceFolder', with: { path: '$made.app' }, keep: 'folder' },
      { call: 'LookElsewhere', with: { grant: '$folder.grant' } },
      { call: 'LookElsewhere', with: { grant: 'none' }, refused: true },
      { call: 'LookElsewhere', with: { projectId: 'proj_missing' }, refused: true },
      ...opens,
      looks,
      {
        ...brings({
          worktrees: [
            '$found.worktrees.0.key',
            '$found.worktrees.1.key',
            '$found.worktrees.2.key',
            '$found.worktrees.3.key',
            'worktree:/nowhere',
          ],
          setups: ['$found.setups.0.key', '$found.setups.1.key', 'setup:cursor:/nowhere'],
          conversations: ['claude_code:root', 'codex:compass', 'claude_code:silent', 'codex:gone', 'codex:none'],
        }),
        command: 'brought',
        keep: 'brought',
      },
      {
        ...brings({
          worktrees: [
            '$found.worktrees.0.key',
            '$found.worktrees.1.key',
            '$found.worktrees.2.key',
            '$found.worktrees.3.key',
            'worktree:/nowhere',
          ],
          setups: ['$found.setups.0.key', '$found.setups.1.key', 'setup:cursor:/nowhere'],
          conversations: ['claude_code:root', 'codex:compass', 'claude_code:silent', 'codex:gone', 'codex:none'],
        }),
        command: 'brought',
      },
      looks,
      brings({
        worktrees: ['$found.worktrees.0.key', '$found.worktrees.1.key'],
        conversations: ['claude_code:root', 'codex:compass', 'claude_code:lima'],
      }),
      { call: 'GetBoard', with: { projectId: '$project.id' } },
      { call: 'SearchTasks', with: { projectId: '$project.id', text: 'gyroscope fixture' } },
    ],
  },
  {
    name: 'a conversation had in a worktree after it came in, brought into its task',
    seed: 'opened',
    folders,
    steps: [
      worktrees,
      ...opens,
      looks,
      brings({ worktrees: ['$found.worktrees.0.key', '$found.worktrees.1.key', '$found.worktrees.2.key', '$found.worktrees.3.key'] }),
      {
        byHand: [
          {
            write: '$made.~/.claude/projects/<run->-home-conductor-workspaces-app-lima/late.jsonl',
            text: claude(LIMA, 'And test the lima export'),
          },
        ],
      },
      looks,
      brings({ conversations: ['claude_code:late'] }),
    ],
  },
  {
    name: 'what couldn’t come in as a whole, said where it stays with all of it to try again',
    seed: 'opened',
    folders,
    steps: [
      worktrees,
      ...opens,
      looks,
      { beside: [{ refuses: 'INSERT', of: 'brought_in' }] },
      { ...brings({ worktrees: ['$found.worktrees.0.key'], conversations: ['codex:compass'] }) },
      { beside: [{ takes: 'brought_in' }] },
      brings({ worktrees: ['$found.worktrees.0.key'], conversations: ['codex:compass'] }),
    ],
  },
  {
    name: 'a message to a conversation its tool still has open, waiting until it is closed there',
    seed: 'opened',
    folders,
    steps: [
      ...opens,
      brings({ conversations: ['claude_code:root', 'codex:compass'] }),
      { call: 'GetBoard', with: { projectId: '$project.id' }, keep: 'board' },
      running('claude --resume root', 'vim root'),
      { ...says('$board.tasks.0.threadId'), refused: true },
      says('$board.tasks.1.threadId'),
      // Opened from inside it, its arguments don't name the session: its own record does, while its process is Claude Code's.
      running('claude'),
      { byHand: [{ write: '$made.~/.claude/sessions/411.json', text: '{"pid":411,"sessionId":"root"}' }] },
      { ...says('$board.tasks.0.threadId'), refused: true },
      running('python3 serve.py'),
      says('$board.tasks.0.threadId'),
      running('codex resume compass'),
      { ...says('$board.tasks.1.threadId'), refused: true },
      // Where the processes can't be listed nothing can be told, and it goes.
      { byHand: [{ write: '$made.~/bin/ps', text: '#!/bin/sh\nexit 1\n' }] },
      says('$board.tasks.1.threadId'),
    ],
  },
]
