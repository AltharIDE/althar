import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, symlinkSync, utimesSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'

import { removeTreeSync } from '@althar/testing'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from 'vitest'

import {
  checkSetup,
  frontOf,
  matcherProblem,
  parseClaudeAnswers,
  parseCodexAnswers,
  pluginProblem,
  type SetupIo,
} from '../../../src/agents/tools/setupHealth'

/*
 * Whether each part of the person's own setup loads, for the Rust to say the same (apps/runtime/crates/place/tests/
 * agents/tool_setup.rs): frontmatter, hook matchers and plugin manifests as Claude Code reads them, what the agents'
 * commands answer, and a whole check of a home: what each agent was asked, and what was kept. What a TOML parser says of
 * a broken file is its own words, so no case holds any. Every value made up.
 */

const { vector, kept } = vectors(new URL('../../../../../apps/runtime/crates/place/tests/vectors/tool-setup.json', import.meta.url))

const FRONTS: ReadonlyArray<string> = [
  '---\nname: a\ndescription: fine\n---\nb',
  '---\r\nname: a\r\ndescription: fine\r\n---\r\nb',
  '\uFEFF---\nname: a\n---',
  '---\nname: a\ndescription: [unclosed\n---\nb',
  '---\nname: a\ndescription: Use when: it breaks\n---\nb',
  '---\nname: "a\ndescription: x\n---\nb',
  '---\nname: a\n\tdescription: x\n---\nb',
  '---\nname: a\n- list\n---\nb',
  'Just a body.',
  '---\nname: a\nnever closed',
  '---\n---\nb',
  '---\n# only words\n\n---\nb',
  ' --- \nname: a\n ---\nb',
  '---\nname: 12\ndescription:\n  - a\n---\nb',
  '---\nname: "  "\ndescription: |\n  two\n  lines\n---\nb',
  '',
]

const MATCHERS: ReadonlyArray<string> = [
  '',
  '*',
  ' * ',
  'Bash',
  'Bashh',
  'bash',
  'bsah',
  'bash|wrte',
  'bash|wrte|grpe',
  'Edit|write',
  'Edit|Write',
  'MyOwnTool',
  'MyOwnTool|Bashh',
  'Task',
  'Tsk',
  '|',
  '||Bashh|',
  'mcp__github__create_issue',
  'mcp__github__create_issue|Bashh',
  'mcp__.*',
  'Notebook.*',
  '(unclosed',
  '[a-',
  'a{2,1}',
  '(?<name>Bash)',
  '(?<=x)Bash',
  '^Bash$',
  'Bash(git *)',
  '+',
  'NotebookEditt',
  'WebFecth',
]

const PLUGINS: ReadonlyArray<string> = [
  '{ nope',
  '[]',
  'null',
  '"p"',
  '{"version":"1.0.0"}',
  '{"name":""}',
  '{"name":"  "}',
  '{"name":3}',
  '{"name":"my plugin"}',
  '{"name":"p","version":1}',
  '{"name":"p","version":null}',
  '{"name":"p","defaultEnabled":"yes"}',
  '{"name":"p","displayName":2}',
  '{"name":"p","keywords":"a, b"}',
  '{"name":"p","keywords":["a",2]}',
  '{"name":"p","keywords":null}',
  '{"name":"p","description":{"en":"x"},"homepage":"not a link","author":"me"}',
  '{"name":"p","author":{"email":"a@b.c"}}',
  '{"name":"p","author":{"name":"A","email":3}}',
  '{"name":"p","homepage":"mailto:a@b.c"}',
  '{"name":"p","homepage":"https://"}',
  '{"name":"p","repository":{"url":"x"},"license":1}',
  '{"name":"p","engines":{"claude-code":2}}',
  '{"name":"p","engines":">=2.1"}',
  '{"name":"p","engines":[]}',
  '{"name":"p","version":"1","description":"d","author":{"name":"A","email":"a@b.c"},"homepage":"https://x.dev","repository":"https://github.com/a/b","license":"MIT","keywords":["a"],"engines":{"claude-code":">=2.1.0","other":3}}',
]

const answer = (id: string, response: unknown, subtype = 'success') =>
  JSON.stringify({ type: 'control_response', response: { subtype, request_id: id, response } })
const started = (agents: unknown) => answer('althar-initialize', { agents })
const settings = (errors: unknown) => answer('althar-settings', { effective: {}, errors })
const CLAUDE_SAYS: ReadonlyArray<string> = [
  'Invalid API key',
  started([{ name: 'good' }]),
  `${started([{ name: 'good' }])}\n${settings([]).slice(0, 60)}`,
  `{"type":"system"}\n${started([{ name: 'good' }, { name: 3 }, 'x'])}\r\n  ${settings([
    { file: '/h/.claude/settings.json', path: 'permissions.defaultMode', message: 'Invalid value.' },
    { file: '/h/.claude/settings.json', message: 'No path.' },
    { path: 'no.file', message: 'x' },
  ])}`,
  `${settings([])}\n${answer('althar-initialize', {})}`,
  `${answer('althar-initialize', { agents: [] }, 'error')}\n${settings([])}`,
]

const listed = (data: unknown) => `{"id":1,"result":{}}\n${JSON.stringify({ id: 2, result: { data } })}`
const CODEX_SAYS: ReadonlyArray<string> = [
  'error: unexpected argument',
  '{"id":1,"result":{}}',
  listed([]).slice(0, 34),
  `WARNING: no PATH\n${listed([])}`,
  '{"id":2,"result":{"data":[]}}',
  [
    '{"method":"configWarning","params":{"summary":"Invalid configuration; using defaults.","details":"/h/.codex/config.toml:2:10: unclosed table","path":"/h/.codex/config.toml"}}',
    '{"method":"configWarning","params":{"summary":"It needs namespaces.","details":null}}',
    '{"method":"configWarning","params":{"summary":"  Two\\n lines ","path":"/h/.codex/config.toml"}}',
    '{"method":"configWarning","params":{"path":"/h/.codex/config.toml"}}',
    listed([
      {
        cwd: '/tmp/x',
        errors: [
          { path: '/h/.agents/skills/bad/SKILL.md', message: 'missing field `description`' },
          { path: 3, message: 'x' },
        ],
      },
    ]),
  ].join('\n'),
  // Its config.toml unreadable, it lists no skill at all: an error for the folder, which says nothing of each skill.
  listed([{ cwd: '/tmp/x', skills: [], errors: [{ path: '/tmp/x', message: 'failed to reload' }] }]),
  '{"id":2,"error":{"message":"no"}}',
]

const agent = (name: string, description = 'Reviews a change.') => `---\nname: ${name}\ndescription: ${description}\n---\nBody.\n`
const noDescription = (name: string) => `---\nname: ${name}\n---\nb`

const BEFORE = '2026-11-08T08:00:00.000Z'
const ASKED = '2026-11-08T09:00:00.000Z'
const NOW = '2026-11-08T10:00:00.000Z'
const LATELY = '2026-11-08T09:58:00.000Z'

/** More than is read of one file. */
const LONG = 'x'.repeat(70 * 1024)

type Files = Readonly<Record<string, string>>
interface Check {
  readonly at: string
  /** Written before the check, the time a file is changed the check's own. */
  readonly write?: Files
  readonly claude?: string
  readonly codex?: string
}
interface Given {
  /** Files (`-> path` for a link, `$LONG` for more than is read of one) in the home, each last changed before the agents were asked. */
  readonly files: Files
  /** What was kept before, `$HOME` in it the home. */
  readonly kept?: unknown
  readonly checks: ReadonlyArray<Check>
}

const put = (home: string, files: Files, at: string) => {
  for (const [path, holds] of Object.entries(files)) {
    const file = join(home, path)
    mkdirSync(dirname(file), { recursive: true })
    if (holds.startsWith('-> ')) {
      symlinkSync(join(home, holds.slice(3)), file)
      continue
    }
    writeFileSync(file, holds.replaceAll('$HOME', home).replace('$LONG', LONG))
    utimesSync(file, new Date(at), new Date(at))
  }
}

const checked = async ({ files, kept: before, checks }: Given) => {
  const home = realpathSync(mkdtempSync(join(tmpdir(), 'althar-setup-vectors-')))
  const folder = join(home, 'profile')
  try {
    put(home, files, BEFORE)
    if (before !== undefined) put(home, { 'profile/setup-health.json': JSON.stringify(before) }, BEFORE)
    const gives: Array<unknown> = []
    for (const { at, write, ...says } of checks) {
      put(home, write ?? {}, at)
      const asked: Array<unknown> = []
      const io: SetupIo = { homeDir: home, env: {}, folder, now: () => at }
      await checkSetup(io, async (command, args, lines, done, env) => {
        const printed = says[command as 'claude' | 'codex']
        const enough = printed === undefined ? null : done(printed)
        asked.push({ command, args, lines: lines('/tmp/empty').map((line) => JSON.parse(line) as unknown), env: env ?? {}, enough })
        return printed
      })
      const record = join(folder, 'setup-health.json')
      const said = JSON.stringify({
        asked: (asked as Array<{ command: string }>).toSorted((a, b) => (a.command < b.command ? -1 : 1)),
        kept: existsSync(record) ? JSON.parse(readFileSync(record, 'utf8')) : null,
      })
      gives.push(JSON.parse(said.replaceAll(home, '$HOME')))
    }
    return gives
  } finally {
    removeTreeSync(home)
  }
}

const once = (more: Partial<Check> = {}): ReadonlyArray<Check> => [{ at: NOW, ...more }]
const heard = (more: Record<string, unknown>) => ({ checkedAt: ASKED, ...more })

const HOMES: ReadonlyArray<readonly [name: string, given: Given]> = [
  ['an empty home', { files: {}, checks: once({ claude: `${started([])}\n${settings([])}`, codex: listed([]) }) }],
  [
    'each part Althar reads itself, one of each broken file',
    {
      files: {
        '.claude/settings.json': JSON.stringify({
          hooks: {
            PreToolUse: [
              { matcher: 'Bashh', hooks: [{ type: 'command', command: 'true' }] },
              { matcher: 'Edit', hooks: [{ type: 'command', command: 'true' }] },
              { matcher: 'Edit|wrte', hooks: [{ type: 'command', command: 'true' }] },
              { matcher: 3 },
              'not a hook',
            ],
            SessionStart: [{ matcher: 'Bashh' }],
            PostToolUse: { matcher: 'Bashh' },
            PermissionRequest: [{ matcher: '(open' }],
          },
          enabledPlugins: { 'fine@market': true, 'off@market': false, 'gone@market': true },
        }),
        '.claude/agents/review-agent.md': '---\nname: review-agent\n\tdescription: x\n---\nb',
        '.claude/agents/nodesc.md': noDescription('nodesc'),
        '.claude/agents/bare.md': 'A body.',
        '.claude/agents/deep/noname.md': '---\ndescription: x\n---\nb',
        '.claude/agents/good.md': agent('good', '[lenient'),
        '.claude/agents/notes.txt': 'not one',
        '.claude/commands/ok.md': 'Just a prompt.',
        '.claude/commands/deep/broken.md': '---\ndescription: x\n\tallowed-tools: y\n---\nb',
        '.claude/output-styles/fine.md': '---\nname: fine\ndescription: x\n---\nb',
        '.claude/output-styles/odd.md': '---\nname: a\n\tdescription: x\n---\nb',
        '.claude/skills/fine/SKILL.md': agent('fine'),
        '.claude/skills/odd/SKILL.md': '---\nname: odd\n\tdescription: x\n---\nb',
        '.claude/skills/empty/README.md': 'no skill',
        '.agents/skills/half/SKILL.md': noDescription('half'),
        '.agents/skills/whole/SKILL.md': agent('whole'),
        '.agents/skills/linked': '-> .claude/skills/odd',
        '.codex/skills/lonely/SKILL.md': noDescription('lonely'),
        '.codex/skills/.system/hidden/SKILL.md': noDescription('hidden'),
        'plugin/.claude-plugin/plugin.json': '{"name":"fine","version":2}',
        '.claude/plugins/installed_plugins.json': JSON.stringify({
          version: 2,
          plugins: { 'fine@market': [{ installPath: '$HOME/plugin' }], 'off@market': [{ installPath: '$HOME/plugin' }] },
        }),
      },
      checks: once(),
    },
  ],
  [
    'a settings file that isn’t JSON is one part, and nothing in it is read further',
    { files: { '.claude/settings.json': '{ "hooks": ' }, checks: once() },
  ],
  [
    'what the agents said, while each file is as it was when they said it',
    {
      files: {
        '.claude/settings.json': '{ "permissions": { "defaultMode": "weird" } }',
        '.claude/agents/good.md': agent('good'),
        '.claude/agents/shadowed.md': agent('shadowed'),
        '.claude/agents/odd.md': noDescription('odd'),
        '.codex/config.toml': 'model = 3\n',
        '.agents/skills/bad/SKILL.md': agent('bad'),
      },
      kept: heard({
        claudeSaid: {
          at: ASKED,
          agents: ['good', 'odd', 'Explore'],
          errors: [{ file: '$HOME/.claude/settings.json', path: 'permissions.defaultMode', message: 'Invalid value.' }],
        },
        codexSaid: {
          at: ASKED,
          config: [{ path: '$HOME/.codex/config.toml', words: 'Invalid configuration; using defaults.' }],
          skills: [{ path: '$HOME/.agents/skills/bad/SKILL.md', message: 'invalid\n  YAML' }],
        },
      }),
      checks: [
        { at: '2026-11-08T09:01:00.000Z' },
        {
          at: '2026-11-08T09:02:00.000Z',
          write: {
            '.claude/settings.json': '{}',
            '.codex/config.toml': 'model = "gpt"\n',
            '.agents/skills/bad/SKILL.md': agent('bad'),
            '.claude/agents/shadowed.md': agent('shadowed'),
          },
        },
      ],
    },
  ],
  [
    'what an agent said a day ago no longer stands, and one that can’t be asked keeps what it said until then',
    {
      files: { '.claude/agents/shadowed.md': agent('shadowed') },
      kept: heard({ claudeSaid: { at: ASKED, agents: [] }, codexSaid: { at: '2026-11-07T09:00:00.000Z', config: [] } }),
      checks: [
        { at: NOW, codex: 'error: no such command' },
        { at: '2026-11-09T09:30:00.000Z', codex: listed([]) },
      ],
    },
  ],
  [
    'the agents asked at most every few minutes, the files each time',
    {
      files: { '.claude/agents/nodesc.md': noDescription('nodesc') },
      kept: { checkedAt: LATELY, claudeSaid: { at: LATELY, agents: [] } },
      checks: [
        { at: NOW, claude: `${started([{ name: 'a' }])}\n${settings([])}` },
        { at: '2026-11-08T10:01:00.000Z', write: { '.claude/agents/nodesc.md': agent('nodesc') } },
        { at: '2026-11-08T10:03:00.000Z', claude: `${started([{ name: 'nodesc' }])}\n${settings([])}`, codex: listed([]) },
      ],
    },
  ],
  [
    'a config.toml Althar can’t see, while the ask that told of it stands',
    {
      files: {},
      kept: { checkedAt: LATELY, codexSaid: { at: LATELY, config: [{ path: '$HOME/.codex/config.toml', words: 'invalid type' }] } },
      checks: [{ at: NOW }, { at: '2026-11-08T10:30:00.000Z' }],
    },
  ],
  [
    'only so much of a file read, and nothing said of what can’t be told from that',
    {
      files: {
        '.claude/agents/long.md': `---\nname: long\ndescription: $LONG\n---\nb`,
        '.claude/agents/short.md': `${noDescription('short')}$LONG`,
      },
      checks: once(),
    },
  ],
  ['a damaged record is none at all', { files: {}, kept: 'not a record', checks: once() }],
  [
    'a record half of which reads',
    {
      files: {},
      kept: { checkedAt: LATELY, claudeSaid: { agents: [] }, codexSaid: 3, parts: [{ kind: 'hook' }, 3] },
      checks: once(),
    },
  ],
]

describe.skipIf(process.platform === 'win32')('whether the person’s own setup loads', () => {
  it('as each file is read, and as each agent answers', () => {
    const front = (text: string) => {
      const read = frontOf(text)
      if (read.kind !== 'read') return read
      const texts = Object.entries(read.data).filter(([, value]) => typeof value === 'string')
      return { kind: 'read', texts: Object.fromEntries(texts) }
    }
    for (const text of FRONTS) vector(`front ${JSON.stringify(text)}`, { front: text }, front(text))
    for (const matcher of MATCHERS) vector(`matcher ${JSON.stringify(matcher)}`, { matcher }, matcherProblem(matcher) ?? null)
    for (const plugin of PLUGINS) vector(`plugin ${plugin}`, { plugin }, pluginProblem(plugin) ?? null)
    CLAUDE_SAYS.forEach((claude, n) => vector(`Claude Code’s answer ${n}`, { claude }, parseClaudeAnswers(claude) ?? null))
    CODEX_SAYS.forEach((codex, n) => vector(`Codex’s answer ${n}`, { codex }, parseCodexAnswers(codex, { homeDir: '/h' }) ?? null))
  })
  for (const [name, given] of HOMES) it(name, async () => vector(name, { home: given }, await checked(given)))
  afterAll(kept)
})
