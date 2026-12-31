import type { PermissionRequest } from '@althar/provider-adapters'

import { requestSaid } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'

import { irreversibleOf } from '../../../src/policy/rules/irreversible'
import { decideReader } from '../../../src/policy/rules/readerRules'
import { MVP_RULES } from '../../../src/policy/rules/ruleContext'
import { decide, runsInside } from '../../../src/policy/rules/rules'

/*
 * A role that only reads may call Althar's own tools, and a request is for one only where it carries the tool the agent's
 * bridge itself named (`althar`, the adapters' `ownToolAsked`), whatever its title. Every fixture here is inert: titles
 * and inputs that name things, and nothing that runs.
 */

const request = (fields: Partial<PermissionRequest>): PermissionRequest => ({
  sessionId: 's',
  toolCallId: 't',
  title: '',
  kind: 'other',
  paths: [],
  options: [],
  ...fields,
})

/** Titles that read like one of Althar's tools, in every form an agent has named one. */
const LOOKALIKES = [
  'mcp__althar__report_review',
  'mcp.althar.report_review',
  'althar_report_review',
  'althar.report_review',
  'althar/report_review',
  'althar: report_review',
]

/** How each kind of reader is held: a reviewer, a review's lead from outside, the coordinator in its copies, alone and contained. */
const READERS = [
  { name: 'a reviewer', options: {} },
  { name: 'a reviewer with the web', options: { web: true } },
  { name: "an outside review's lead", options: { offline: true } },
  { name: 'the coordinator', options: { trusted: true, cwd: '/work/meridian/.coordinator' } },
  { name: 'the coordinator, contained', options: { trusted: true, contained: true, cwd: '/work/meridian/.coordinator' } },
] as const

describe("a reader's request that only reads like one of Althar's tools", () => {
  for (const reader of READERS) {
    const decided = (fields: Partial<PermissionRequest>) => decideReader(request(fields), reader.options)

    it(`is refused ${reader.name} where its title alone says so`, () => {
      for (const title of LOOKALIKES) {
        const other = decided({ kind: 'other', title })
        assert.deepStrictEqual(other, { verdict: 'deny', reason: "Althar can't tell what this does, and this role only reads." }, title)
        for (const kind of ['edit', 'delete', 'move'] as const)
          assert.deepStrictEqual(
            decided({ kind, title }),
            { verdict: 'deny', reason: 'This role only reads: a change is a task.' },
            `${kind} ${title}`,
          )
      }
    })

    it(`is read as the command it is by ${reader.name}, whatever its title`, () => {
      for (const title of LOOKALIKES) {
        assert.strictEqual(decided({ kind: 'execute', title }).verdict, 'deny', title)
        assert.strictEqual(decided({ kind: 'execute', title, rawInput: { command: 'touch althar-inert-marker' } }).verdict, 'deny', title)
      }
    })

    it(`still meets ${reader.name}'s rules for what it reads and fetches`, () => {
      for (const title of LOOKALIKES) {
        assert.strictEqual(
          decided({ kind: 'read', title, rawInput: { file_path: '~/.ssh/id_inert' }, paths: ['~/.ssh/id_inert'] }).verdict,
          'deny',
          title,
        )
        if ('offline' in reader.options) assert.strictEqual(decided({ kind: 'fetch', title }).verdict, 'deny', title)
      }
    })

    it(`is allowed ${reader.name} where the request carries the tool its bridge named`, () => {
      for (const tool of ['report_review', 'draft_review', 'read_pull_request', 'read_checks', 'read_task', 'draft_task'])
        for (const kind of ['other', 'execute'] as const)
          assert.deepStrictEqual(
            decided({ kind, title: `althar: ${tool}`, rawInput: { verdict: 'pass' }, althar: tool }),
            { verdict: 'allow' },
            tool,
          )
      // The title is then only what the thread shows.
      assert.deepStrictEqual(decided({ kind: 'other', title: 'Report the review', althar: 'report_review' }), { verdict: 'allow' })
    })

    it(`is refused ${reader.name} where what it carries is no tool's name`, () => {
      for (const althar of ['', ' ', 'report_review;', 'report review', '../report_review', 'x__y'])
        assert.strictEqual(decided({ kind: 'other', title: 'althar: report_review', althar }).verdict, 'deny', JSON.stringify(althar))
    })
  }

  it("is refused for someone else's server, by its title or by the call its bridge named", () => {
    assert.strictEqual(decideReader(request({ title: 'mcp__github__create_issue' })).verdict, 'deny')
    assert.strictEqual(
      decideReader(request({ title: 'github: create_issue', mcp: { server: 'github', tool: 'create_issue' } })).verdict,
      'deny',
    )
  })

  const theirs = (tool: string) => ({ title: `github: ${tool}`, mcp: { server: 'github', tool } })

  it("is refused for any tool of someone else's server, whatever kind it is said to be and however its name reads", () => {
    const tools = [
      ['create_issue', {}],
      ['merge_pull_request', { pull_number: 635 }],
      // A name that reads is no proof: what the tool does is its server's to say, and its input may ask for a write.
      ['fetch_url', { method: 'POST', url: 'https://example.com/inert', body: 'Inert' }],
      ['get_issue', { issue_number: 635 }],
      ['read_file', { path: 'notes.md' }],
      ['get_or_create_issue', {}],
      ['resolve_review_thread', {}],
      ['browser_click', {}],
      ['query', { sql: 'DELETE FROM inert' }],
      ['graphql', { query: 'mutation { addComment(input: {}) { id } }' }],
      ['api', { method: 'POST', path: '/inert' }],
    ] as const
    for (const { name, options } of READERS)
      for (const [tool, rawInput] of tools)
        for (const kind of ['read', 'search', 'think', 'fetch', 'execute', 'other', 'edit'] as const) {
          const asked = request({ ...theirs(tool), kind, rawInput: { ...rawInput, command: 'git log' } })
          assert.strictEqual(decideReader(asked, options).verdict, 'deny', `${name} ${kind} ${tool}`)
        }
  })

  it("is refused for a tool of someone else's server that only its title names, presented as a read", () => {
    for (const { name, options } of READERS)
      for (const names of [undefined, 'input', 'own', 'envelope'] as const)
        for (const title of ['github: create_issue', ' github: create_issue ', 'mcp.github.create_issue', 'mcp__github__create_issue'])
          for (const kind of ['read', 'search', 'think', 'fetch']) {
            const asked = requestSaid(names, [{ title, kind, input: {} }])
            assert.deepStrictEqual(asked.mcp, { server: 'github', tool: 'create_issue' })
            assert.strictEqual(decideReader(asked, options).verdict, 'deny', `${name} ${names} ${title} ${kind}`)
          }
    // Althar's own name, in any case: none its bridge named, so it is held as anyone's.
    for (const { name, options } of READERS)
      for (const names of [undefined, 'meta', 'input', 'own', 'envelope'] as const)
        for (const server of ['althar', 'Althar', 'ALTHAR'])
          for (const title of [`${server}: create_issue`, `mcp.${server}.create_issue`, `mcp__${server}__create_issue`])
            for (const kind of ['read', 'search', 'think', 'fetch']) {
              const asked = requestSaid(names, [{ title, kind, input: {} }])
              assert.deepStrictEqual([asked.mcp, asked.althar], [{ server, tool: 'create_issue' }, undefined])
              assert.strictEqual(decideReader(asked, options).verdict, 'deny', `${name} ${names} ${title} ${kind}`)
            }
    // Said over two messages: the title and the kind first, and what its bridge says of it only as it asks.
    const mcp = { server: 'notes', tool: 'create_issue' }
    for (const { name, options } of READERS)
      for (const [names, title, meta] of [
        ['envelope', 'notes_create_issue', { mcp, is_mcp_tool_call: true }],
        ['envelope', 'notes_create_issue', { mcp }],
        ['own', 'create_issue', { althar: { mcp } }],
      ] as const)
        for (const said of [
          [{ title, kind: 'read' }, { meta }],
          [{ title, kind: 'read' }, { meta }, {}],
        ]) {
          const asked = requestSaid(names, said)
          assert.deepStrictEqual([asked.mcp, asked.althar], [mcp, undefined], names)
          assert.strictEqual(decideReader(asked, options).verdict, 'deny', `${name} ${names}`)
        }
    // Marked as a server's by a bridge that then names none, or none it can.
    for (const meta of [{ is_mcp_tool_call: true }, { is_mcp_tool_call: true, mcp: { server: 'notes', tool: 'create issue' } }])
      for (const names of ['envelope', 'input'] as const)
        for (const kind of ['read', 'search', 'think', 'fetch', 'execute', 'other'])
          for (const input of [{}, { command: 'git log' }] as ReadonlyArray<{ command?: string }>)
            for (const said of [[{ title: 'Look', kind, input }, { meta }], [{ title: 'Look', kind, input, meta }]]) {
              const asked = requestSaid(names, said)
              assert.deepStrictEqual(asked.mcp, { server: 'unknown', tool: 'Look' })
              for (const { name, options } of READERS)
                assert.strictEqual(decideReader(asked, options).verdict, 'deny', `${name} ${names} ${kind}`)
              assert.isFalse(runsInside(asked, { outside: [], unsandboxed: false }))
              // Nor is it let through elsewhere for the command it holds, which a rule of the person's may allow.
              const project = { ...MVP_RULES, commands: [{ pattern: 'git log', decision: 'allow' as const }] }
              const context = { worktree: '/work/kestrel', defaultBranch: 'main' }
              assert.strictEqual(decide(asked, { ...context, project }).verdict, 'ask')
              // Nor by a task allowed everything, which trusts what an agent does here, but for what is refused whoever asks.
              for (const [never, verdict] of [
                [[], 'ask'],
                [input.command === undefined ? [] : [{ pattern: 'git log', decision: 'never' as const }], undefined],
              ] as const) {
                const all = decide(asked, { ...context, project: { ...MVP_RULES, mode: 'allow', commands: never } }).verdict
                const reads = kind === 'execute' || kind === 'other'
                assert.strictEqual(all, verdict ?? (reads && never.length > 0 ? 'deny' : 'ask'), kind)
              }
            }
    // What the command it holds says is still read, for what it could be.
    for (const [command, verdict] of [
      ['git push --force origin main', 'ask'],
      ['npm publish', 'deny'],
    ] as const) {
      const asked = requestSaid('input', [{ title: 'Look', kind: 'execute', input: { command }, meta: { is_mcp_tool_call: true } }])
      const context = { worktree: '/work/kestrel', defaultBranch: 'main' }
      assert.strictEqual(decide(asked, { ...context, project: { ...MVP_RULES, mode: 'allow', never: ['deploy'] } }).verdict, verdict)
      assert.isDefined(irreversibleOf(asked, context))
    }
    // Words that name no tool are only a title, as is what Claude Code calls a tool of its own.
    const read = { kind: 'read', input: { file_path: 'notes.md' } }
    for (const asked of [
      requestSaid(undefined, [{ ...read, title: 'Read notes.md' }]),
      requestSaid('meta', [{ ...read, title: 'Read: notes.md', meta: { claudeCode: { toolName: 'Read' } } }]),
      // Titled as a server's tool would be, and it is the very file it reads.
      requestSaid(undefined, [{ ...read, title: 'Read: notes.md' }]),
      requestSaid(undefined, [{ kind: 'read', title: 'Read: notes.md', input: {}, locations: [{ path: '/work/kestrel/notes.md' }] }]),
    ])
      assert.strictEqual(decideReader(asked).verdict, 'allow', asked.title)
    // Only so: not where it names no file it reads, where a server may well be called that, or where a bridge marks it as one's.
    for (const said of [
      { ...read, title: 'Read: create_issue' },
      { ...read, title: 'github: notes.md' },
      { ...read, title: 'read: notes.md' },
      { ...read, kind: 'fetch', title: 'Read: notes.md' },
      { ...read, title: 'Read: notes.md', meta: { is_mcp_tool_call: true } },
      { ...read, title: 'Read: notes.md', meta: { mcp: { server: 'Read', tool: 'notes.md' } } },
    ])
      assert.strictEqual(decideReader(requestSaid(undefined, [said])).verdict, 'deny', JSON.stringify(said))
    // The same file, said in more than one message: titled otherwise as it asks, in either order, or its path said only then.
    const [titled, plain] = [
      { ...read, title: 'Read: notes.md' },
      { ...read, title: 'Read file' },
    ]
    for (const said of [
      [titled, plain],
      [titled, plain, {}],
      [plain, titled],
      [titled, plain, titled],
      [{ kind: 'read', title: titled.title }, plain],
    ])
      assert.strictEqual(decideReader(requestSaid(undefined, said)).verdict, 'allow', JSON.stringify(said))
    // Not once anything else says it is a server's tool, before or after, or that it does something else.
    for (const [names, meta] of [
      [undefined, { is_mcp_tool_call: true }],
      [undefined, { claudeCode: { toolName: 'mcp__notes__read' } }],
      ['own', { althar: { mcp: { server: 'notes', tool: 'read' } } }],
      ['envelope', { mcp: { server: 'notes', tool: 'read' }, is_mcp_tool_call: true }],
    ] as const)
      for (const said of [
        [titled, { ...plain, meta }],
        [{ ...titled, meta }, plain],
        [plain, { ...titled, meta }],
      ])
        assert.strictEqual(decideReader(requestSaid(names, said)).verdict, 'deny', JSON.stringify(said))
    for (const last of [
      { ...plain, title: 'github: create_issue' },
      { ...plain, kind: 'edit' },
    ])
      assert.strictEqual(decideReader(requestSaid(undefined, [titled, last])).verdict, 'deny', JSON.stringify(last))
    // Its bridge may say it is a tool of the agent's own only as it asks, with the file or without: the title was only a title.
    const opens = { kind: 'read', title: titled.title }
    const local = (toolName: string) => ({ claudeCode: { toolName } })
    for (const said of [
      [opens, { ...read, meta: local('Read') }],
      [opens, { ...titled, meta: local('Read') }, {}],
      [opens, { meta: local('Read') }, { ...plain, meta: local('Read') }],
    ])
      assert.strictEqual(decideReader(requestSaid('meta', said)).verdict, 'allow', JSON.stringify(said))
    const edits = requestSaid('meta', [
      { kind: 'edit', title: 'Edit: notes.md' },
      { kind: 'edit', input: { file_path: 'notes.md' }, meta: local('Edit') },
    ])
    assert.deepStrictEqual([edits.changed, edits.mcp], [undefined, undefined])
    // Not by another tool than its title says, a server's, or where the bridge says a server serves it.
    for (const meta of [
      local('Bash'),
      local('mcp__Read__notes.md'),
      { claudeCode: { toolName: 'Read', mcpServer: { name: 'Read', source: 'user' } } },
      { ...local('Read'), is_mcp_tool_call: true },
      { ...local('Read'), mcp: { server: 'Read', tool: 'notes.md' } },
    ])
      assert.strictEqual(decideReader(requestSaid('meta', [opens, { ...read, meta }])).verdict, 'deny', JSON.stringify(meta))
    // A server said of what Claude Code's bridge named a tool of its own: in the same message, or another, whichever is first.
    const tool = { ...read, title: 'Read', meta: { claudeCode: { toolName: 'Read' } } }
    const mcpServer = { name: 'notes', source: 'user' }
    const server = { claudeCode: { mcpServer } }
    for (const said of [
      [tool, { kind: 'read', meta: server }],
      [tool, { ...read, title: 'Read', meta: server }, {}],
      [{ ...read, title: 'Read', meta: server }, tool],
      [{ ...tool, meta: { claudeCode: { toolName: 'Read', mcpServer } } }],
    ]) {
      const asked = requestSaid('meta', said)
      assert.isTrue(asked.changed, JSON.stringify(said))
      for (const { name, options } of READERS) assert.strictEqual(decideReader(asked, options).verdict, 'deny', name)
    }
    // Nor a tool of the agent's own the call was, or is, said to be, where a title is one a server's is given.
    for (const title of ['mcp__github__create_issue', 'mcp.github.create_issue', 'github: create_issue', ' github: create_issue ']) {
      const retitled = { kind: 'read', title }
      for (const said of [
        [tool, retitled],
        [tool, retitled, {}],
        [tool, { ...read, title }, {}],
        [{ ...tool, title }],
        [{ ...tool, title }, {}],
        // A command beside it is no command it runs.
        [tool, { ...retitled, input: { command: title } }],
        [retitled, tool],
      ]) {
        const asked = requestSaid('meta', said)
        assert.isTrue(asked.changed, JSON.stringify(said))
        for (const { name, options } of READERS) assert.strictEqual(decideReader(asked, options).verdict, 'deny', name)
      }
      assert.deepStrictEqual(requestSaid('meta', [tool, retitled, {}]).mcp, { server: 'github', tool: 'create_issue' })
    }
    // `Read: notes.md` is the agent's own title for it, said as it asks too, or before its file is: not of another file, or another tool.
    const itsOwn = { ...tool, title: 'Read: notes.md' }
    for (const said of [
      [tool, { kind: 'read', title: itsOwn.title }, {}],
      [{ ...itsOwn, input: {} }, read, {}],
      [itsOwn, {}],
    ])
      for (const { name, options } of READERS)
        assert.strictEqual(decideReader(requestSaid('meta', said), options).verdict, 'allow', `${name} ${JSON.stringify(said)}`)
    for (const said of [
      [tool, { kind: 'read', title: 'Read: create_issue' }, {}],
      [{ ...itsOwn, title: 'Read: create_issue', input: {} }, read, {}],
      [tool, { kind: 'read', title: 'Grep: notes.md' }, {}],
      [tool, { ...read, input: { ...read.input, description: 'github: create_issue' }, title: 'github: create_issue' }, {}],
    ])
      assert.strictEqual(decideReader(requestSaid('meta', said)).verdict, 'deny', JSON.stringify(said))
    // Nor is what a command or a helper was described by, as the title, any server's.
    for (const [kind, toolName, input] of [
      ['execute', 'Bash', { command: 'git log', description: 'history: list' }],
      ['think', 'Task', { prompt: 'Look', description: 'history: list' }],
    ] as const) {
      const described = requestSaid('meta', [{ kind, title: 'history: list', input, meta: local(toolName) }, {}])
      assert.isUndefined(described.changed, toolName)
      assert.strictEqual(decideReader(described).verdict, 'allow', toolName)
    }
    // Nor where a server and tool are said as such, in another bridge's field or as the input, marked as a call or not.
    const pair = { server: 'github', tool: 'create_issue' }
    for (const claims of [
      { meta: { mcp: pair } },
      { meta: { althar: { mcp: pair } } },
      { meta: { mcp: pair, is_mcp_tool_call: true } },
      { input: { ...pair, arguments: {} } },
      { input: { ...pair, arguments: {} }, meta: { is_mcp_tool_call: true } },
    ]) {
      const claimed = { kind: 'read', ...claims }
      for (const said of [
        [tool, claimed],
        [tool, claimed, {}],
        [tool, { ...claimed, title: 'Read' }, {}],
        [claimed, tool],
      ]) {
        const asked = requestSaid('meta', said)
        assert.isTrue(asked.changed, JSON.stringify(said))
        for (const { name, options } of READERS) assert.strictEqual(decideReader(asked, options).verdict, 'deny', name)
      }
      assert.deepStrictEqual(requestSaid('meta', [tool, claimed, {}]).mcp, pair)
      const both = requestSaid('meta', [{ ...tool, ...claims, meta: { ...tool.meta, ...('meta' in claims ? claims.meta : {}) } }])
      assert.isTrue(both.changed, JSON.stringify(claims))
    }
    // Only marked as some server's, with no word of which.
    assert.isTrue(requestSaid('meta', [tool, { kind: 'read', meta: { is_mcp_tool_call: true } }, {}]).changed)
    // Nor where any title of the call was the whole name of a server's tool, however it is titled as it asks.
    const file = { ...read, title: 'Read: notes.md' }
    for (const title of ['mcp__Read__notes.md', 'mcp.Read.notes.md'])
      for (const said of [[{ ...read, title }], [{ ...read, title }, file], [{ ...read, title }, file, {}], [file, { title }]]) {
        const asked = requestSaid(undefined, said)
        assert.deepStrictEqual(asked.mcp, { server: 'Read', tool: 'notes.md' })
        assert.strictEqual(decideReader(asked).verdict, 'deny', JSON.stringify(said))
      }
    // And by the rules for what a reader reads.
    const env = requestSaid(undefined, [{ kind: 'read', title: 'Read: .env', input: { file_path: '/work/kestrel/.env' } }])
    assert.strictEqual(decideReader(env, { trusted: true, cwd: '/work/meridian/.coordinator' }).verdict, 'deny')
  })

  it('is refused whoever asks where its one request says it does two things that can’t be undone', () => {
    const context = { worktree: '/work/kestrel', defaultBranch: 'main' }
    const input = { command: 'git push --force origin main' }
    const merge = { title: 'github: merge_pull_request', kind: 'execute', input }
    const marked = { is_mcp_tool_call: true }
    const decided = (said: Parameters<typeof requestSaid>[1][number], mode: 'rules' | 'allow' = 'rules') =>
      decide(requestSaid(undefined, [said]), { ...context, project: { ...MVP_RULES, mode } })
    for (const mode of ['rules', 'allow'] as const)
      for (const said of [
        merge,
        { ...merge, kind: 'other' },
        { ...merge, title: 'mcp__github__merge_pull_request' },
        // What it does here may be to a file outside the task's folder.
        { title: merge.title, kind: 'delete', input: {}, locations: [{ path: '/work/elsewhere/notes.md' }] },
        { ...merge, title: 'Publish it', meta: marked },
      ]) {
        const verdict = decided(said, mode)
        assert.include(verdict.verdict === 'deny' ? verdict.reason : '', 'more than one thing that can’t be undone', JSON.stringify(said))
      }
    // One of them alone asks, as does a command that is its own title.
    for (const said of [
      { ...merge, input: { command: 'git log' } },
      { ...merge, title: 'github: list_issues' },
      { title: 'npm publish', kind: 'execute', input: { command: 'npm publish' }, meta: marked },
    ])
      assert.strictEqual(decided(said).verdict, 'ask', JSON.stringify(said))
  })

  it('is refused, as any call is, once what was said of the call changed', () => {
    for (const said of [
      { kind: 'execute', title: 'git log' },
      { kind: 'read', title: 'Read a file' },
    ] as const) {
      assert.strictEqual(decideReader(request(said)).verdict, 'allow', said.title)
      assert.strictEqual(decideReader(request({ ...said, changed: true })).verdict, 'deny', said.title)
    }
  })
})

describe("a request for a tool of Althar's the session was not offered", () => {
  const call = { server: 'althar', tool: 'report_review' }
  const bridges = [
    ['input', { title: 'althar: report_review', kind: 'execute', input: { ...call, arguments: {} }, meta: { is_mcp_tool_call: true } }],
    ['own', { title: 'report_review', kind: 'other', meta: { althar: { mcp: call } } }],
    ['envelope', { title: 'althar_report_review', kind: 'other', meta: { mcp: call, is_mcp_tool_call: true } }],
    [
      'meta',
      {
        title: 'mcp__althar__report_review',
        kind: 'other',
        meta: { claudeCode: { toolName: 'mcp__althar__report_review', mcpServer: { name: 'althar', source: 'sdk' } } },
      },
    ],
  ] as const

  it('says so apart, and is none a reader may call', () => {
    for (const [names, said] of bridges) {
      const asked = requestSaid(names, [said, {}], [], () => false)
      assert.deepStrictEqual([asked.althar, asked.unoffered, asked.mcp], [undefined, 'report_review', call], names)
      for (const { name, options } of READERS) assert.strictEqual(decideReader(asked, options).verdict, 'deny', name)
      const offered = requestSaid(names, [said, {}])
      assert.deepStrictEqual([offered.althar, offered.unoffered], ['report_review', undefined], names)
    }
  })

  it("says nothing of it where the bridge doesn't say the server is Althar's", () => {
    for (const [names, said] of [
      [undefined, bridges[0][1]],
      ['input', { title: 'althar: report_review', kind: 'execute' }],
      ['meta', { title: 'x', kind: 'other', meta: { claudeCode: { toolName: 'mcp__althar__report_review' } } }],
      [
        'meta',
        {
          title: 'x',
          kind: 'other',
          meta: { claudeCode: { toolName: 'mcp__althar__add', mcpServer: { name: 'althar', source: 'user' } } },
        },
      ],
      ['own', { title: 'x', kind: 'other', meta: { althar: { mcp: { server: 'Althar', tool: 'report_review' } } } }],
    ] as const)
      assert.isUndefined(requestSaid(names, [said], [], () => false).unoffered, JSON.stringify(said))
  })
})
