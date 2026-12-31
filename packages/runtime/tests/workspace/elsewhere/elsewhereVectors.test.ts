import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { zstdCompressSync } from 'node:zlib'

import { vectors } from '@althar/testing/vectors'
import { Effect } from 'effect'
import { afterAll, describe, it } from 'vitest'

import {
  claudeFolder,
  claudeSessions,
  claudeTranscript,
  codexThreads,
  codexTranscript,
  titleFrom,
} from '../../../src/workspace/elsewhere/conversations'
import { lockedInodes, namesIn, openElsewhere, processesOf, toolOf } from '../../../src/workspace/elsewhere/open'
import { madeBy, placesOf } from '../../../src/workspace/elsewhere/places'
import { setupsIn, tomlKey, withPlaces, yamlScript } from '../../../src/workspace/elsewhere/setups'
import { readStores } from '../../../src/workspace/elsewhere/stores'

/*
 * What is read of other tools' work, for the Rust to read the same (apps/runtime/crates/place/tests/elsewhere.rs): each case's
 * files are written, and its databases made, in a folder of its own, `<run>` in what they say and in what is read.
 */

const kept = vectors(new URL('../../../../../apps/runtime/crates/place/tests/vectors/elsewhere.json', import.meta.url))

interface Given {
  readonly files?: Readonly<Record<string, string>>
  /** Files kept compressed with zstd. */
  readonly zst?: Readonly<Record<string, string>>
  readonly databases?: Readonly<Record<string, ReadonlyArray<string>>>
}

/** What `read` answers of a folder made as given, the folder's own path said as `<run>`. */
const inFolder = async (given: Given, read: (root: string) => unknown) => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'althar-vectors-')))
  try {
    const at = (name: string) => {
      const path = join(root, name.replaceAll('<run->', claudeFolder(root)))
      mkdirSync(dirname(path), { recursive: true })
      return path
    }
    for (const [name, text] of Object.entries(given.files ?? {})) writeFileSync(at(name), text.replaceAll('<run>', root))
    for (const [name, text] of Object.entries(given.zst ?? {}))
      writeFileSync(at(name), zstdCompressSync(Buffer.from(text.replaceAll('<run>', root))))
    for (const [name, statements] of Object.entries(given.databases ?? {})) {
      const db = new DatabaseSync(at(name))
      for (const statement of statements) db.exec(statement.replaceAll('<run>', root))
      db.close()
    }
    const said = JSON.stringify(await read(root)) ?? 'null'
    return JSON.parse(said.replaceAll(claudeFolder(root), '<run->').replaceAll(root, '<run>')) as unknown
  } finally {
    rmSync(root, { recursive: true, force: true })
  }
}

/** A row's values, as SQL has them. */
const q = (value: unknown) =>
  value === null ? 'NULL' : `'${(typeof value === 'string' ? value : JSON.stringify(value)).replaceAll("'", "''")}'`
const lines = (...entries: ReadonlyArray<unknown>) =>
  entries.map((entry) => (typeof entry === 'string' ? entry : JSON.stringify(entry))).join('\n')

const YAML: ReadonlyArray<string> = [
  'scripts:\n  setup: bun install\n',
  'scripts:   # what runs\n  # first\n\n  run: x\n  setup: bun install   # all of it\n',
  "scripts:\r\n  setup: 'it''s'\r\n",
  'scripts:\n  setup: "a\\tb \\"c\\""\n',
  'scripts:\n  setup: "\\x41"\n',
  'scripts:\n  setup: |\n    bun install\n      bun run build\n\n    done\n  other: x\n',
  'scripts:\n  setup: >-\n    bun install\n    && done\n',
  'scripts:\n  setup:\n',
  'scripts:\nsetup: x\n',
  'setup: x\n',
  'scripts:\n  setup: |\n',
  '',
]
const TOML: ReadonlyArray<string> = [
  '[setup]\nrun = "bun install"\n',
  '[ setup ] # it\n  run = \'a "b"\'\n[other]\nrun = "x"\n',
  '[setup]\ncwd = "app"\nrun = [\n  "one", # first\n  \'two\',\n]\n',
  '[setup]\nrun = """\nbun install\nbun \\\n   run build\\n"""\n',
  "[setup]\nrun = '''\none\ntwo'''\n",
  '[setup]\nrun = "\\u00e9 \\q"\n',
  '[setup]\nrun = ["one" "two"]\n',
  '[setup]\nrun = 3\n',
  '[other]\nrun = "x"\n',
  '[setup]\n[other]\nrun = "x"\n',
]

const CLAUDE = lines(
  { type: 'summary', summary: 'Rounding' },
  '',
  'not json',
  { type: 'user', isMeta: true, message: { content: 'a note' }, cwd: '<run>/app' },
  {
    type: 'user',
    cwd: '<run>/app',
    gitBranch: 'main',
    timestamp: '2026-11-02T09:00:00.000Z',
    message: { content: '<user_query>Round the amounts\nto the cent</user_query>' },
  },
  { type: 'assistant', timestamp: '2026-11-02T09:00:05Z', message: { id: 'm1', content: [{ type: 'thinking', thinking: 'hm' }] } },
  { type: 'assistant', timestamp: '2026-11-02T09:00:06Z', message: { id: 'm1', content: [{ type: 'text', text: ' Rounding. ' }] } },
  { type: 'assistant', timestamp: '2026-11-02T09:00:07Z', message: { id: 'm1', content: [{ type: 'text', text: 'Done.' }] } },
  { type: 'assistant', timestamp: '2026-11-02T09:00:08Z', message: { id: 'm2', content: 'And tested.' } },
  { type: 'user', message: { content: [{ type: 'tool_result', content: 'x' }] } },
  { type: 'user', message: { content: '<system-reminder>be kind</system-reminder>' } },
  { type: 'user', origin: { kind: 'hook' }, message: { content: 'from a hook' } },
  { type: 'user', isSidechain: true, message: { content: 'aside' } },
  { type: 'user', isCompactSummary: true, message: { content: 'so far' } },
  {
    type: 'user',
    timestamp: '2026-11-02T10:00:00+01:00',
    message: {
      content: [{ type: 'text', text: 'Thanks' }, { type: 'image' }, { type: 'text', text: 'now ship\u2028it' }],
    },
  },
  { type: 'custom-title', customTitle: 'Round amounts' },
)
const CODEX = lines(
  { type: 'session_meta', timestamp: '2026-11-03T08:00:00Z', payload: { id: 't1', cwd: '<run>/app', timestamp: '2026-11-03T08:00:00Z' } },
  { type: 'event_msg', timestamp: '2026-11-03T08:00:01Z', payload: { type: 'user_message', message: ' Add a test ' } },
  { type: 'event_msg', payload: { type: 'agent_message', message: 'Added.' } },
  {
    type: 'event_msg',
    payload: { type: 'item_completed', item: { type: 'UserMessage', content: [{ type: 'text', text: 'And another' }] } },
  },
  {
    type: 'event_msg',
    payload: { type: 'item_completed', item: { type: 'AgentMessage', content: [{ type: 'x', text: 'Two' }, { text: 'now' }] } },
  },
  { type: 'event_msg', payload: { type: 'item_completed', item: { type: 'Reasoning', content: [{ text: 'hm' }] } } },
  { type: 'response_item', payload: { type: 'message', role: 'user', content: [{ type: 'input_text', text: 'left out' }] } },
)
const CODEX_OLD = lines(
  { type: 'session_meta', payload: { id: 't2', cwd: '<run>/app/web', source: 'vscode', git: { branch: 'x' } } },
  {
    type: 'response_item',
    timestamp: 1_762_160_400,
    payload: {
      type: 'message',
      role: 'user',
      content: [
        { type: 'input_text', text: '<environment_context>x</environment_context>' },
        { type: 'input_text', text: 'Fix the header' },
      ],
    },
  },
  { type: 'response_item', payload: { type: 'message', role: 'developer', content: [{ type: 'input_text', text: 'x' }] } },
  { type: 'response_item', payload: { type: 'message', role: 'assistant', content: [{ type: 'output_text', text: 'Fixed.' }] } },
)

const THREADS =
  'CREATE TABLE threads (id TEXT, rollout_path TEXT, cwd TEXT, created_at INTEGER, updated_at INTEGER, source TEXT, title TEXT, archived INTEGER, git_branch TEXT, first_user_message TEXT, name TEXT, agent_role TEXT)'
const thread = (id: string, set: Readonly<Record<string, unknown>> = {}) => {
  const row: Record<string, unknown> = { id, rollout_path: `<run>/${id}.jsonl`, cwd: '<run>/app', created_at: 1_762_160_400, ...set }
  return `INSERT INTO threads (${Object.keys(row).join(', ')}) VALUES (${Object.values(row)
    .map((value) => (typeof value === 'number' ? value : q(value)))
    .join(', ')})`
}

const ORCA_TABLES = [
  'CREATE TABLE profile_state_documents (domain TEXT, payload TEXT, revision INTEGER)',
  'CREATE TABLE profile_state_document_parts_meta (domain TEXT, legacy_revision INTEGER)',
  'CREATE TABLE profile_state_document_parts (domain TEXT, part_key TEXT, payload TEXT, ordinal INTEGER)',
]
const META = {
  displayName: ' Checkout ',
  comment: 'Retry it',
  linkedPR: { url: 'https://github.com/acme/app/pull/12' },
  isArchived: true,
  createdAt: 1_762_160_400_000,
}

const stores: ReadonlyArray<readonly [string, Given]> = [
  ['nothing', {}],
  [
    'an Orca profile, one of its documents in parts',
    {
      files: { 'home/.config/orca/orca-profile-index.json': JSON.stringify({ profiles: [{ id: 'work' }, { id: 3 }] }) },
      databases: {
        'home/.config/orca/profiles/work/profile-state.db': [
          ...ORCA_TABLES,
          `INSERT INTO profile_state_documents VALUES ('settings', ${q({ workspaceDir: '<run>/orca' })}, 1), ('repos', ${q([{ worktreeBasePath: '../trees', path: '<run>/app' }, { worktreeBasePath: '/trees' }, {}])}, 1), ('worktreeMeta', ${q({ 'r::<run>/old': {} })}, 4)`,
          `INSERT INTO profile_state_document_parts_meta VALUES ('worktreeMeta', 4)`,
          `INSERT INTO profile_state_document_parts VALUES ('worktreeMeta', ${q(['r::<run>/two'])}, ${q({ displayName: 'Two' })}, 2), ('worktreeMeta', ${q(['r::<run>/one::a'])}, ${q(META)}, 1), ('worktreeMeta', '"x"', '{}', 3), ('worktreeMeta', ${q(['no path'])}, '{}', 4)`,
        ],
      },
    },
  ],
  [
    'an older Orca, by its file, and one whose parts are behind',
    {
      files: {
        'home/.config/Orca/profiles/local-default/orca-data.json': JSON.stringify({
          worktreeMeta: { 'r::<run>/one': { ...META, linkedPR: { url: 'https://x.test/nothing' }, orcaCreatedAt: '2026-11-01' } },
        }),
      },
      databases: {
        'home/.config/orca/profiles/local-default/profile-state.db': [
          ...ORCA_TABLES,
          `INSERT INTO profile_state_documents VALUES ('worktreeMeta', ${q({ 'r::<run>/kept': { displayName: 'Kept' } })}, 5)`,
          `INSERT INTO profile_state_document_parts_meta VALUES ('worktreeMeta', 4)`,
        ],
      },
    },
  ],
  [
    'T3 Code',
    {
      files: {
        'home/.t3/userdata/settings.json': JSON.stringify({
          worktreesDirectory: '<run>/t3',
          previousWorktreesDirectories: ['<run>/was', 3, ' '],
        }),
      },
      databases: {
        'home/.t3/userdata/statev2.sqlite': [
          'CREATE TABLE orchestration_v2_projection_threads (title TEXT, created_at TEXT, archived_at TEXT, deleted_at TEXT, payload_json TEXT)',
          `INSERT INTO orchestration_v2_projection_threads VALUES ('One', '2026-11-01T10:00:00Z', NULL, NULL, ${q({ worktreePath: '<run>/one', linkedPullRequest: { url: 'https://x.test/1', number: 7 } })}), ('Two', NULL, 'x', NULL, ${q({ worktreePath: '<run>/two', linkedPullRequest: { url: 'https://x.test/1', number: 7.5 } })}), ('Gone', NULL, NULL, 'x', ${q({ worktreePath: '<run>/three' })}), ('None', NULL, NULL, NULL, 'x')`,
        ],
      },
    },
  ],
  [
    'an older T3 Code',
    {
      databases: {
        'home/.t3/userdata/statev2.sqlite': [
          'CREATE TABLE projection_threads (title TEXT, worktree_path TEXT, created_at TEXT, deleted_at TEXT)',
          `INSERT INTO projection_threads VALUES (' ', '<run>/one', 'never', NULL), ('Two', NULL, NULL, NULL)`,
        ],
      },
    },
  ],
  [
    'Paradev, and Superset before it',
    {
      databases: {
        'home/.paradev/host/org/host.db': [
          'CREATE TABLE workspaces (worktree_path TEXT, name TEXT, archived_at INTEGER, created_at INTEGER, pull_request_id TEXT)',
          'CREATE TABLE pull_requests (id TEXT, url TEXT, pr_number INTEGER)',
          'CREATE TABLE projects (worktree_base_dir TEXT)',
          `INSERT INTO pull_requests VALUES ('p', 'https://x.test/pull/9', 9)`,
          `INSERT INTO workspaces VALUES ('<run>/one', 'One', NULL, 1762160400000, 'p'), ('<run>/two', '', 3, NULL, NULL)`,
          `INSERT INTO projects VALUES ('<run>/bases'), (NULL)`,
        ],
        'home/.superset/local.db': [
          'CREATE TABLE workspaces (worktree_path TEXT)',
          `INSERT INTO workspaces VALUES ('<run>/one'), ('<run>/three'), (NULL)`,
        ],
      },
      files: { 'home/.paradev/local.db': 'not a database' },
    },
  ],
]

const setups: ReadonlyArray<readonly [string, Readonly<Record<string, string>>]> = [
  ['none', { 'README.md': '# app\n' }],
  [
    'Conductor’s, with the files it copies in',
    {
      'conductor.json': '{ // theirs\n "scripts": { "setup": "cp $CONDUCTOR_ROOT_PATH/.env . && bun install" } }',
      '.worktreeinclude': '# secrets\n.env\n*.local\n!x\n\nconfig/dev.json\n',
    },
  ],
  ['Conductor’s by its settings', { '.conductor/settings.toml': '[scripts]\nsetup = "echo ${CONDUCTOR_DEFAULT_BRANCH}"\n' }],
  [
    'several',
    {
      'conductor.json': '[]',
      'orca.yaml': 'scripts:\n  setup: |\n    cd $ORCA_WORKTREE_PATH\n    echo $ORCA_WORKSPACE_NAMED $CONDUCTOR_WORKSPACE_NAME\n',
      't3.json': '{"scripts":[{"command":"one","runOnWorktreeCreate":true},{"command":"two"},{"runOnWorktreeCreate":true}]}',
      '.paradev/config.toml': '[install]\nrun = "bun install"\ncwd = "app\'s"\n[setup]\nrun = ["echo $SUPERSET_ROOT_PATH", ""]\n',
      '.superset/config.json': '{"setup":["never"]}',
      '.cursor/worktrees.json': '{"setup-worktree":["npm ci"],"setup-worktree-unix":"setup.sh"}',
    },
  ],
  [
    'older ones, and one that can’t be read beside another',
    {
      'conductor.json': '{"scripts":{"setup":"bun install"}}',
      'orca.yaml': 'scripts:\n  setup: "\\x41"\n',
      '.superset/config.json': '{"setup":["one"," two "]}',
      '.cursor/worktrees.json': '{"setup-worktree":"npm ci && ./x.sh"}',
    },
  ],
]

// Their paths are a Unix computer's, as the file has them.
describe.skipIf(process.platform === 'win32')('other tools’ work, as vectors', () => {
  afterAll(() => kept.kept())

  it('has the places each tool keeps it in, and is told by where it is', () => {
    const envs: ReadonlyArray<Readonly<Record<string, string>>> = [
      {},
      { XDG_CONFIG_HOME: '/x', CLAUDE_CONFIG_DIR: '/c', CODEX_HOME: ' ', T3CODE_HOME: '/t', SUPERSET_HOME_DIR: '/s' },
    ]
    for (const [index, env] of envs.entries())
      for (const system of ['linux', 'darwin'] as const)
        kept.vector(`places on ${system}, ${index}`, { kind: 'places', env, system }, placesOf('/home/me', env, system))
    const places = placesOf('/home/me', {}, 'linux')
    const roots = { orca: ['/orca'], t3: ['/t3/'], paradev: ['/paradev'] }
    for (const path of [
      '/home/me/conductor/workspaces/app/lima',
      '/w/app/.conductor/lima',
      '/home/me/orca/workspaces/x',
      '/orca',
      '/orcas/x',
      '/home/me/.t3/worktrees/app/x',
      '/t3/x',
      '/home/me/.superset/worktrees/app/x',
      '/paradev/x',
      '/home/me/.cursor/worktrees/x',
      '/home/me/.codex/worktrees/1/app',
      '/w/app/.claude/worktrees/x',
      '/w/other',
    ])
      for (const codexMarked of [false, true])
        kept.vector(
          `made by, ${path}, ${codexMarked}`,
          { kind: 'made', path, repository: '/w/app', codexMarked, roots },
          madeBy({ path, repository: '/w/app', codexMarked }, places, roots),
        )
  })

  it('has setups, read as each tool’s own code reads them', async () => {
    for (const [index, body] of YAML.entries())
      kept.vector(`yaml ${index}`, { kind: 'yaml', body, key: 'setup' }, yamlScript(body, 'setup'))
    for (const [index, body] of TOML.entries())
      kept.vector(`toml ${index}`, { kind: 'toml', body, table: 'setup', key: 'run' }, tomlKey(body, 'setup', 'run') ?? null)
    for (const [tool, command] of [
      ['conductor', 'echo $CONDUCTOR_ROOT_PATH ${CONDUCTOR_WORKSPACE_PATH}'],
      ['conductor', 'echo $CONDUCTOR_ROOT_PATHS'],
      ['orca', 'echo $ORCA_WORKSPACE_NAME'],
      ['cursor', 'cp "$ROOT_WORKTREE_PATH/.env" .'],
      ['hand', 'echo $ORCA_ROOT_PATH'],
    ] as const)
      kept.vector(
        `placed for ${tool}, ${command}`,
        { kind: 'placed', tool, command, root: "/w/it's", branch: 'main' },
        withPlaces(tool, command, "/w/it's", 'main'),
      )
    for (const [name, files] of setups)
      kept.vector(`setups, ${name}`, { kind: 'setups', files }, await inFolder({ files }, (root) => setupsIn(root, 'main')))
  })

  it('has stores, read from a copy', async () => {
    for (const [name, given] of stores)
      kept.vector(
        `stores, ${name}`,
        { kind: 'stores', ...given },
        await inFolder(given, async (root) => {
          const { worktrees, roots } = await readStores(placesOf(join(root, 'home'), {}, 'linux'))
          return { worktrees, roots }
        }),
      )
  })

  it('has conversations, listed and read whole', async () => {
    for (const cwd of ['/w/my app/é', 'C:\\w\\app', `/w/${'deep/'.repeat(50)}`, '/w/😀'])
      kept.vector(`folder of ${cwd}`, { kind: 'folder', cwd }, claudeFolder(cwd))
    for (const words of [' Round\nthem ', 'x'.repeat(81), `${'word '.repeat(16)}and more`, ''])
      kept.vector(`title from ${JSON.stringify(words)}`, { kind: 'title', words }, titleFrom(words))
    const claude: Given = {
      files: {
        'home/.claude/projects/<run->-app/one.jsonl': CLAUDE,
        'home/.claude/projects/<run->-app/went-on.jsonl': lines(CLAUDE, { type: 'continued-in' }),
        'home/.claude/projects/<run->-app/empty.jsonl': '',
        'home/.claude/projects/<run->-app/notes.txt': 'x',
        'home/.claude/projects/<run->-app-web/two.jsonl': lines(
          { type: 'ai-title', aiTitle: 'By the agent' },
          { type: 'user', cwd: '<run>/app/web', message: { content: 'Hello' } },
        ),
        'home/.claude/projects/<run->-app-2/three.jsonl': lines({ type: 'user', cwd: '<run>/app-2', message: { content: 'Not here' } }),
      },
    }
    kept.vector(
      'Claude Code’s sessions',
      { kind: 'claude', ...claude },
      await inFolder(claude, async (root) => {
        const found = await claudeSessions(placesOf(join(root, 'home'), {}, 'linux'), [join(root, 'app')])
        return found.toSorted((a, b) => a.id.localeCompare(b.id)).map(({ branch: _branch, ...one }) => one)
      }),
    )
    const listed: Given = {
      files: { 'home/.codex/session_index.jsonl': lines({ id: 't3', thread_name: 'Named' }, 'x') },
      databases: {
        'home/.codex/state_4.sqlite': [THREADS, thread('old')],
        'home/.codex/state_15.sqlite': [
          THREADS,
          thread('t1', { first_user_message: 'First words\nmore', source: 'cli', updated_at: 1_762_160_500 }),
          thread('t2', { title: 'Titled', name: 'Called', cwd: '<run>/app/web' }),
          thread('t3', { title: 'Titled' }),
          thread('t4'),
          thread('archived', { archived: 1 }),
          thread('exec', { source: 'exec' }),
          thread('sub', { source: '{"subagent":"x"}' }),
          thread('role', { agent_role: 'reviewer' }),
          thread('elsewhere', { cwd: '<run>/other' }),
        ],
      },
    }
    const threads = (given: Given) =>
      inFolder(given, async (root) => {
        const found = await codexThreads(placesOf(join(root, 'home'), {}, 'linux'), [join(root, 'app')])
        return found.toSorted((a, b) => a.id.localeCompare(b.id)).map(({ branch: _branch, ...one }) => one)
      })
    kept.vector('Codex’s threads, by its database', { kind: 'codex', ...listed }, await threads(listed))
    const rolled: Given = {
      files: {
        'home/.codex/sessions/2026/11/03/rollout-a-t1.jsonl': CODEX,
        'home/.codex/sessions/2026/11/03/rollout-b-t3.jsonl': lines({
          type: 'session_meta',
          payload: { id: 't3', cwd: '<run>/app', source: 'exec' },
        }),
        'home/.codex/sessions/2026/11/03/other.jsonl': CODEX,
      },
      zst: {
        'home/.codex/sessions/2026/11/01/rollout-c-t2.jsonl.zst': CODEX_OLD,
        'home/.codex/sessions/2026/11/03/rollout-a-t1.jsonl.zst': CODEX_OLD,
      },
    }
    // When each file was last written is this run's own.
    const undated = (await threads(rolled)) as ReadonlyArray<{ readonly lastAt?: string }>
    kept.vector(
      'Codex’s threads, by its rollouts',
      { kind: 'codex', ...rolled },
      undated.map(({ lastAt: _lastAt, ...one }) => one),
    )
    kept.vector(
      'what was said to Claude Code',
      { kind: 'said', agent: 'claude_code', files: { 'a.jsonl': CLAUDE } },
      await inFolder({ files: { 'a.jsonl': CLAUDE } }, (root) => claudeTranscript(join(root, 'a.jsonl'))),
    )
    kept.vector(
      'what was said to Codex',
      { kind: 'said', agent: 'codex', files: { 'a.jsonl': CODEX } },
      await inFolder({ files: { 'a.jsonl': CODEX } }, (root) => codexTranscript(join(root, 'a.jsonl'))),
    )
    kept.vector(
      'what was said to an older Codex, compressed since',
      { kind: 'said', agent: 'codex', zst: { 'a.jsonl.zst': CODEX_OLD } },
      await inFolder({ zst: { 'a.jsonl.zst': CODEX_OLD } }, (root) => codexTranscript(join(root, 'a.jsonl'))),
    )
  })

  it('is told open by a tool’s processes, its records and the locks held', async () => {
    const listing = '  412 /usr/bin/claude --resume x\n\r\n9 codex\r\n  nonsense\n 7 \n'
    kept.vector('processes listed', { kind: 'listed', listing }, processesOf(listing))
    for (const args of [
      'claude --resume x',
      '/home/a/.local/bin/claude',
      'node /usr/lib/node_modules/@anthropic-ai/claude-code/cli.js -r x',
      '"C:\\Program Files\\nodejs\\node.exe" C:\\npm\\node_modules\\@anthropic-ai\\claude-code\\cli.js',
      'C:\\Users\\a\\.local\\bin\\claude.EXE --resume x',
      'codex resume x',
      "bun '/x y/@openai/codex/bin/codex.js' resume x",
      '/x/vendor/bin/codex resume x',
      'vim notes-about-claude.md',
      'grep claude',
      'bash -c claude',
      'node',
      '',
    ])
      kept.vector(`process: ${args}`, { kind: 'process', args }, toolOf(args))
    for (const [agent, args] of [
      ['claude_code', 'claude --resume one'],
      ['claude_code', 'claude --resume=one --verbose'],
      ['codex', '"C:\\npm\\codex.cmd" resume "one"'],
      ['claude_code', 'claude --resume other'],
      ['claude_code', 'codex resume one'],
      ['claude_code', 'claude /tmp/one.jsonl'],
      ['claude_code', 'claude /tmp/one'],
    ] as const)
      kept.vector(`names one, ${agent}: ${args}`, { kind: 'names', agent, args, id: 'one' }, namesIn({ pid: 1, args }, agent, 'one'))
    const locks = [
      '6: FLOCK  ADVISORY  WRITE 2977689 00:24:68426857 0 EOF',
      '211: OFDLCK ADVISORY  WRITE -1 00:24:1767 0 0',
      '7: POSIX  ADVISORY  READ 1234 fd:01:5512 0 EOF',
      '8: -> FLOCK  ADVISORY  WRITE 99 00:24:4242 0 EOF',
    ].join('\n')
    kept.vector(
      'locks held',
      { kind: 'locks', locks },
      [...lockedInodes(locks)].toSorted((a, b) => a - b),
    )
    const record = {
      'home/.claude/sessions/412.json': '{"pid":412,"sessionId":"one","kind":"interactive"}',
      'home/.claude/sessions/413.json': '{ not json',
    }
    const lock = { 'home/.codex/thread-writer-locks/one.lock': '' }
    const opens: ReadonlyArray<
      readonly [string, 'claude_code' | 'codex', Readonly<Record<string, string>>, 'linux' | 'win32', ReadonlyArray<string> | null]
    > = [
      ['a record whose process is Claude Code’s', 'claude_code', record, 'linux', ['/usr/bin/claude']],
      ['a record whose number is another’s since', 'claude_code', record, 'linux', ['/usr/bin/python3 serve.py']],
      ['a record whose process is gone', 'claude_code', record, 'linux', []],
      ['a record where processes can’t be listed', 'claude_code', record, 'linux', null],
      ['a lock file nobody holds', 'codex', lock, 'linux', ['codex']],
      ['a lock on Windows, where none is read', 'codex', lock, 'win32', ['C:\\codex\\codex.exe']],
      ['one named in its arguments on Windows', 'codex', lock, 'win32', ['C:\\codex\\codex.exe resume one']],
    ]
    for (const [name, agent, files, system, running] of opens) {
      const processes = running?.map((args) => ({ pid: 412, args })) ?? null
      const read = await inFolder({ files }, (root) =>
        Effect.runPromise(
          openElsewhere([{ agent, id: 'one' }], placesOf(join(root, 'home'), {}, 'linux'), {
            platform: system,
            processes: Effect.succeed(processes),
          }),
        ),
      )
      kept.vector(`open: ${name}`, { kind: 'open', agent, id: 'one', files, system, processes }, read)
    }
  })
})
