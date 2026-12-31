import { describe, expect, it } from 'vitest'

import { type CallSaid, heardOf, overtakes, personsCallOf, replacesArguments, type Said } from '../../src/servers/callSaid'
import { ownToolAsked, type ToolNames } from '../../src/servers/mcpCalls'

/*
 * The one rule over all that is said of a call: a table of every bridge, registered or not, by what a message changes, by
 * where in the call it comes; and controls, the messages each supported agent's bridge really sends, which never change a
 * call. Inert: names, titles and inputs, and nothing that runs.
 */

type Bridge = ToolNames | 'by title' | 'by input'
const namesOf = (bridge: Bridge): ToolNames | undefined => (bridge === 'by title' || bridge === 'by input' ? undefined : bridge)

/** A call to a server's tool as each bridge opens it; the last two are agents whose bridge names its tools nowhere Althar knows. */
const opening: Record<Bridge, (server: string, tool: string) => Said> = {
  meta: (server, tool) => ({
    title: `${server}: ${tool}`,
    kind: 'other',
    input: {},
    meta: { claudeCode: { toolName: `mcp__${server}__${tool}` } },
  }),
  input: (server, tool) => ({
    title: `${server}: ${tool}`,
    kind: 'execute',
    input: { server, tool, arguments: {} },
    meta: { is_mcp_tool_call: true },
  }),
  own: (server, tool) => ({ title: tool, kind: 'other', input: { cwd: '/tmp' }, meta: { althar: { mcp: { server, tool } } } }),
  envelope: (server, tool) => ({
    title: `${server}_${tool}`,
    kind: 'other',
    input: { arguments: {} },
    meta: { mcp: { server, tool }, is_mcp_tool_call: true },
  }),
  'by title': (server, tool) => ({ title: `mcp__${server}__${tool}`, kind: 'other', input: { page: 1 } }),
  'by input': (server, tool) => ({ title: 'Tool call', kind: 'other', input: { server, tool, arguments: {} } }),
}
const BRIDGES = Object.keys(opening) as ReadonlyArray<Bridge>

/** What a message says that disagrees with a call to `notes`' `list`, each with nothing else said. */
const changes: Readonly<Record<string, Said>> = {
  'a command as its title': { title: 'git push --force origin main' },
  'another tool as its title': { title: 'mcp__github__merge_pull_request' },
  'plain words as its title': { title: 'Look around' },
  'another call as its input': { input: { server: 'github', tool: 'merge_pull_request', arguments: {} } },
  'a command as its input': { input: { command: 'git push --force origin main' } },
  'a command as its input, by its other name': { input: { cmd: ['git', 'push', '--force', 'origin', 'main'] } },
  'another kind': { kind: 'delete' },
  'a command, its title, kind and input': { title: 'git push', kind: 'execute', input: { command: 'git push' } },
}
/** Another tool, said where only Claude Code's bridge names one. */
const elsewhere: Said = { meta: { claudeCode: { toolName: 'mcp__github__merge_pull_request' } } }
/** What a bridge says in its own field, or in another's, that disagrees, by itself. */
const bridgeChanges: Partial<Record<Bridge, ReadonlyArray<Said>>> = {
  meta: [
    { meta: { claudeCode: { toolName: 'mcp__github__merge_pull_request' } } },
    { meta: { claudeCode: { toolName: 'Bash' } } },
    // The tool's own name again, under a title that names another call.
    { title: 'mcp__github__merge_pull_request', meta: { claudeCode: { toolName: 'mcp__notes__list' } } },
    { title: 'mcp.github.merge_pull_request', meta: { claudeCode: { toolName: 'mcp__notes__list' } } },
    { title: 'github: merge_pull_request', meta: { claudeCode: { toolName: 'mcp__notes__list' } } },
    { meta: { claudeCode: { mcpServer: { name: 'github', source: 'user' } } } },
    { meta: { claudeCode: { mcpServer: { name: 'althar', source: 'sdk' } } } },
  ],
  input: [{ meta: { is_mcp_tool_call: false } }, elsewhere],
  own: [elsewhere, { meta: { althar: { mcp: { server: 'github', tool: 'merge_pull_request' } } } }],
  envelope: [{ meta: { mcp: { server: 'github', tool: 'merge_pull_request' } } }, { meta: { is_mcp_tool_call: false } }, elsewhere],
  'by title': [elsewhere],
  'by input': [elsewhere],
}

/** Another tool than `notes`' `list`, said in a field no bridge but its own fills, beside whatever else a message says. */
const fields: Readonly<Record<string, Readonly<Record<string, unknown>>>> = {
  'Claude Code’s, another tool': { claudeCode: { toolName: 'mcp__notes__update' } },
  'Claude Code’s, a tool of its own': { claudeCode: { toolName: 'Bash' } },
  'Claude Code’s, another server': { claudeCode: { mcpServer: { name: 'github', source: 'user' } } },
  'Claude Code’s, a server another than its tool’s': {
    claudeCode: { toolName: 'mcp__github__list', mcpServer: { name: 'notes', source: 'user' } },
  },
  'Althar’s own': { althar: { mcp: { server: 'notes', tool: 'update' } } },
  'Antigravity’s': { mcp: { server: 'notes', tool: 'update' } },
}
/** The field each bridge names its own tools in, which it is judged by elsewhere. */
const itsOwn: Partial<Record<Bridge, string>> = { meta: 'claudeCode', own: 'althar', envelope: 'mcp' }

const idOnly: Said = {}
const heard = (bridge: Bridge, messages: ReadonlyArray<Said>): ReadonlyArray<CallSaid> => {
  const each: Array<CallSaid> = []
  for (const message of messages) each.push(heardOf(each.at(-1) ?? {}, message, namesOf(bridge)))
  return each
}
const own = (bridge: Bridge, call: CallSaid) =>
  call.changed === true || call.named !== true
    ? undefined
    : ownToolAsked(call.call, { claudeCode: { mcpServer: call.server } }, namesOf(bridge), () => true)

describe('a call said to be something else', () => {
  for (const bridge of BRIDGES)
    it(`is changed until it ends, on a bridge that names its tools ${bridge}, whatever changes and wherever it comes`, () => {
      const said = [
        ...Object.entries(changes),
        ...(bridgeChanges[bridge] ?? []).map((change) => [`the bridge's own ${JSON.stringify(change)}`, change] as const),
      ]
      const open = opening[bridge]('notes', 'list')
      for (const [what, change] of said) {
        const orders: ReadonlyArray<readonly [string, ReadonlyArray<Said>, number]> = [
          // The request says it, then a retry by the id alone.
          ['in the request', [open, change, idOnly], 1],
          // An update does, then the request and its retry say nothing.
          ['in an update', [open, idOnly, change, idOnly, idOnly], 2],
          // Said and then taken back, whole: which of them is true can't be told.
          ['and taken back', [open, change, open, idOnly], 1],
          // Another change on top of it, a harmless one last.
          ['and changed again', [open, change, { title: 'echo inert' }, idOnly], 1],
          // The call it became named as Althar's, in full.
          ["and named Althar's", [open, change, opening[bridge]('althar', 'report_review'), idOnly], 1],
        ]
        for (const [where, messages, at] of orders) {
          const each = heard(bridge, messages)
          expect(
            each.map((call) => call.changed === true),
            `${what} ${where}`,
          ).toEqual(messages.map((_, index) => index >= at))
          for (const call of each) expect(own(bridge, call), `${what} ${where}`).toBeUndefined()
        }
      }
    })

  it('is changed by another tool named in a field of another bridge’s, though the same message names the call as before', () => {
    for (const bridge of BRIDGES) {
      const open = opening[bridge]('notes', 'list')
      const same = { claudeCode: { toolName: 'mcp__notes__list' }, althar: { mcp: { server: 'notes', tool: 'list' } } }
      expect(
        heard(bridge, [open, { ...open, meta: { ...same, ...(open.meta as object | undefined) } }]).at(-1)?.changed,
        bridge,
      ).toBeUndefined()
      for (const [what, field] of Object.entries(fields)) {
        if (itsOwn[bridge] !== undefined && itsOwn[bridge] in field) continue
        const both: Said = { ...open, meta: { ...(open.meta as object | undefined), ...field } }
        const of = (messages: ReadonlyArray<Said>) => heard(bridge, messages).map((call) => call.changed === true)
        expect([of([open, both, idOnly]), of([both, idOnly])], `${bridge}, ${what}`).toEqual([
          [false, true, true],
          [true, true],
        ])
      }
    }
  })

  it('is changed by an input marked as the call itself that names another, and never by one unmarked', () => {
    const update = { server: 'notes', tool: 'update', arguments: {} }
    const mark = { is_mcp_tool_call: true }
    for (const bridge of ['meta', 'own'] as const) {
      const open = opening[bridge]('althar', 'report_review')
      const of = (...messages: ReadonlyArray<Said>) => heard(bridge, messages).map((call) => call.changed === true)
      const marked: Said = { ...open, input: update, meta: { ...(open.meta as object), ...mark } }
      expect([of(marked, idOnly), of(open, marked, idOnly)], bridge).toEqual([
        [true, true],
        [false, true, true],
      ])
      // Marked in one message and given in another, either first.
      expect(of({ ...open, input: update }, { meta: mark }), bridge).toEqual([false, true])
      expect(of(open, { meta: mark }, { ...open, input: update }), bridge).toEqual([false, false, true])
      // Marked and the same call, or the tool's own arguments, which may hold any words.
      expect(of({ ...marked, input: { server: 'althar', tool: 'report_review', arguments: {} } }, idOnly), bridge).toEqual([false, false])
      expect(of({ ...open, input: update }, idOnly), bridge).toEqual([false, false])
    }
  })

  it('is read by a field of another bridge’s on an agent Althar doesn’t know, and never as Althar’s own', () => {
    const says = (field: string, server: string, tool: string): Said => {
      const pair = { mcp: { server, tool } }
      return { title: 'Look at the notes', kind: 'read', meta: field === 'althar' ? { althar: pair } : pair }
    }
    for (const field of ['althar', 'mcp']) {
      const each = heard('by title', [says(field, 'notes', 'list'), says(field, 'notes', 'update'), idOnly])
      expect(each.map((call) => [call.changed, call.call?.tool])).toEqual([
        [undefined, 'list'],
        [true, 'update'],
        [true, 'update'],
      ])
      const [althar] = heard('by title', [says(field, 'althar', 'report_review')])
      expect([althar!.named, own('by title', althar!), personsCallOf(althar!)]).toEqual([undefined, undefined, undefined])
    }
    const two = { althar: { mcp: { server: 'notes', tool: 'list' } }, mcp: { server: 'notes', tool: 'update' } }
    expect(heard('by title', [{ title: 'Look', meta: two }])[0]!.changed).toBe(true)
  })

  it('is overtaken by another contradiction in any field, and never by the same one said again', () => {
    const open = opening['by input']('notes', 'list')
    const others: Readonly<Record<string, Readonly<Record<string, unknown>>>> = {
      'Claude Code’s, a third tool': { claudeCode: { toolName: 'mcp__notes__remove' } },
      'Althar’s own, a third tool': { althar: { mcp: { server: 'notes', tool: 'remove' } } },
      'Antigravity’s, a third tool': { mcp: { server: 'notes', tool: 'remove' } },
    }
    const both = { ...fields, ...others }
    for (const [first, one] of Object.entries(both))
      for (const [second, other] of Object.entries(both)) {
        const [before, after, retry] = heard('by input', [{ ...open, meta: one }, { ...open, meta: other }, idOnly])
        expect([overtakes(before!, after!), overtakes(after!, retry!)], `${first}, then ${second}`).toEqual([first !== second, false])
      }
  })

  it('is changed by a server another than its own by name, though Claude Code would write the two alike', () => {
    const of = (bridge: Bridge, ...messages: ReadonlyArray<Said>) => heard(bridge, messages).map((call) => call.changed === true)
    const pair = (server: string) => ({ mcp: { server, tool: 'list' } })
    const also = (open: Said, more: object): Said => ({ ...open, meta: { ...(open.meta as object | undefined), ...more } })
    // Said as such in two fields, each of them the name itself.
    expect(of('input', also(opening.input('notes_v2', 'list'), pair('notes.v2')), idOnly)).toEqual([true, true])
    expect(of('input', opening.input('notes_v2', 'list'), { meta: pair('notes.v2') })).toEqual([false, true])
    expect(of('own', also(opening.own('notes.v2', 'list'), pair('notes_v2')))).toEqual([true])
    expect(of('envelope', also(opening.envelope('notes.v2', 'list'), { althar: pair('notes_v2') }))).toEqual([true])
    expect(of('by input', also(opening['by input']('notes_v2', 'list'), { claudeCode: { mcpServer: { name: 'notes.v2' } } }))).toEqual([
      true,
    ])
    const marked = { ...opening.own('notes_v2', 'list'), input: { server: 'notes.v2', tool: 'list' } }
    expect(of('own', also(marked, { is_mcp_tool_call: true }))).toEqual([true])
    expect(of('by title', { title: 'Look', meta: { althar: pair('notes.v2'), ...pair('notes_v2') } })).toEqual([true])
    // Beside a name Claude Code wrote, either may be the server's own; once one is said, another is another server.
    for (const bridge of ['meta', 'by title'] as const) {
      const written: Said = { title: 'mcp__notes_v2__list', kind: 'other', meta: { claudeCode: { toolName: 'mcp__notes_v2__list' } } }
      expect(of(bridge, also(written, pair('notes.v2')), idOnly), bridge).toEqual([false, false])
      expect(of(bridge, also(written, { ...pair('notes.v2'), althar: pair('notes_v2') })), bridge).toEqual([true])
    }
    const served: Said = {
      title: 'notes_v2: list',
      meta: { claudeCode: { toolName: 'mcp__notes_v2__list', mcpServer: { name: 'notes.v2', source: 'user' } } },
    }
    expect(of('meta', also(served, pair('notes.v2')), served, idOnly)).toEqual([false, false, false])
    expect(of('meta', served, { meta: pair('notes_v2') })).toEqual([false, true])
    expect(of('meta', also(served, pair('notes_v2')))).toEqual([true])
    const other = { claudeCode: { toolName: 'mcp__notes_v2__list', mcpServer: { name: 'notes_v2', source: 'user' } } }
    expect(of('meta', { title: 'notes.v2: list', meta: other })).toEqual([true])
  })

  it('is changed by a server said after an input marked as the call named another, though Claude Code would write the two alike', () => {
    const open: Said = {
      title: 'Look at the notes',
      kind: 'read',
      input: { server: 'notes.v2', tool: 'list' },
      meta: { claudeCode: { toolName: 'mcp__notes_v2__list' }, is_mcp_tool_call: true },
    }
    const served = (name: string): Said => ({ meta: { claudeCode: { mcpServer: { name, source: 'user' } } } })
    const each = heard('meta', [open, served('notes_v2'), idOnly])
    expect(each.map((call) => call.changed)).toEqual([undefined, true, true])
    // What it is asked about keeps the input it showed.
    expect(each.at(-1)?.rawInput).toEqual(open.input)
    expect(heard('meta', [open, served('notes.v2'), idOnly]).map((call) => call.changed)).toEqual([undefined, undefined, undefined])
    // Marked by a message of its own, or said before it.
    const { is_mcp_tool_call: _, ...meta } = open.meta as Record<string, unknown>
    const late = [{ ...open, meta }, { meta: { is_mcp_tool_call: true } }, served('notes_v2')]
    expect(heard('meta', late).map((call) => call.changed)).toEqual([undefined, undefined, true])
    expect(heard('meta', [{ ...open, input: {}, meta }, served('notes_v2'), open]).map((call) => call.changed)).toEqual([
      undefined,
      undefined,
      true,
    ])
  })

  it('is overtaken by whatever else its request would now be judged by, though what it is now stays the same', () => {
    const open = { ...opening['by input']('notes', 'list'), meta: { claudeCode: { toolName: 'mcp__notes__update' } } }
    const [before] = heard('by input', [open])
    for (const more of [{ saidInputs: [{ page: 2 }] }, { saidMore: true as const }, { saidPaths: ['/tmp/a'] }, { saidKinds: ['delete'] }])
      expect(overtakes(before!, { ...before!, ...more }), JSON.stringify(more)).toBe(true)
    expect(overtakes(before!, { ...before! })).toBe(false)
  })

  it('keeps every name it was given, each once, for whoever decides it', () => {
    const words = (bridge: Bridge, ...messages: ReadonlyArray<Said>) =>
      heard(bridge, messages)
        .at(-1)
        ?.saidAs?.map((one) => one.words)
    const open = opening['by input']('notes', 'list')
    const other = { ...open, meta: { claudeCode: { toolName: 'mcp__github__merge_pull_request' } } }
    expect(words('by input', other, idOnly, other)).toEqual(['notes: list', 'github: merge_pull_request', 'Tool call'])
    expect(
      words('meta', opening.meta('notes', 'list'), { meta: { claudeCode: { mcpServer: { name: 'github', source: 'project' } } } }),
    ).toEqual(['notes: list', 'github: list (project)'])
    expect(words('own', opening.own('notes', 'list'), { input: { command: 'git push --force' } })).toEqual([
      'notes: list',
      'git push --force',
    ])
    expect(words('by title', opening['by title']('notes', 'list'), { title: 'git push' })).toEqual(['notes: list', 'git push'])
  })

  it('keeps what a changed call last said for a retry by its id alone', () => {
    const open: Said = {
      ...opening.own('notes', 'list'),
      input: { server: 'notes', tool: 'update' },
      meta: { is_mcp_tool_call: true, althar: { mcp: { server: 'notes', tool: 'list' } } },
    }
    const [before, retry] = heard('own', [open, idOnly])
    expect([retry!.rawInput, retry!.kind, overtakes(before!, retry!)]).toEqual([open.input, 'other', false])
  })

  it('is changed for one of Althar’s own as for any other', () => {
    for (const bridge of ['meta', 'input', 'own', 'envelope'] as const)
      for (const [what, change] of Object.entries(changes)) {
        const each = heard(bridge, [opening[bridge]('althar', 'report_review'), change, idOnly])
        expect(
          each.slice(1).map((call) => [call.changed, own(bridge, call)]),
          `${bridge} ${what}`,
        ).toEqual([
          [true, undefined],
          [true, undefined],
        ])
      }
  })

  it('is changed where a command, or another tool, becomes an MCP call', () => {
    const merge = opening.meta('github', 'merge_pull_request')
    const bash: Said = { title: 'git push', kind: 'execute', input: { command: 'git push' }, meta: { claudeCode: { toolName: 'Bash' } } }
    expect(heard('meta', [bash, merge, idOnly]).map((call) => call.changed)).toEqual([undefined, true, true])
    const command: Said = { title: 'git push', kind: 'execute', input: { command: 'git push' } }
    for (const bridge of ['input', 'envelope', 'by title', 'by input'] as const)
      expect(
        heard(bridge, [command, opening[bridge]('notes', 'list'), idOnly]).map((call) => call.changed),
        bridge,
      ).toEqual([undefined, true, true])
  })

  const named = (tool: string, server?: string) => ({
    claudeCode: { toolName: `mcp__${tool}`, ...(server === undefined ? {} : { mcpServer: { name: server, source: 'user' } }) },
  })

  it('is changed by the server a request reports, where the title it began with named another', () => {
    const list = { title: 'mcp.notes.list__merge', meta: named('notes__list__merge') }
    expect(heard('meta', [list, { meta: named('notes__list__merge', 'notes') }, idOnly]).map((call) => call.changed)).toEqual([
      undefined,
      undefined,
      undefined,
    ])
    expect(heard('meta', [list, { meta: named('notes__list__merge', 'notes__list') }, idOnly]).map((call) => call.changed)).toEqual([
      undefined,
      true,
      true,
    ])
  })

  it('is changed as it opens where its own words disagree', () => {
    const foreign = { claudeCode: { toolName: 'mcp__althar__draft_task', mcpServer: { name: 'althar', source: 'project' } } }
    const cases: ReadonlyArray<readonly [Bridge, Said]> = [
      ['meta', { title: 'althar: draft_task', kind: 'other', meta: foreign }],
      ['meta', { ...opening.meta('althar', 'report_review'), title: 'mcp__github__merge_pull_request' }],
      ['meta', { ...opening.meta('althar', 'report_review'), title: 'github: merge_pull_request' }],
      // Another server and tool, though their names run together read the same.
      ['meta', { ...opening.meta('althar', 'report_review'), title: 'mcp.althar_report.review' }],
      ['meta', { ...opening.meta('althar', 'report_review'), title: 'mcp__althar_report__review' }],
      ['meta', { ...opening.meta('althar', 'report_review'), title: 'althar_report: review' }],
      [
        'meta',
        {
          title: 'Look',
          meta: { claudeCode: { toolName: 'mcp__althar__report_review', mcpServer: { name: 'althar_report', source: 'user' } } },
        },
      ],
      // Where the name itself holds what parts a server from its tool: by the server reported, and with none.
      ['meta', { title: 'mcp.notes__list.merge_pull_request', meta: named('notes__list__merge_pull_request', 'notes') }],
      ['meta', { title: 'notes__list: merge_pull_request', meta: named('notes__list__merge_pull_request', 'notes') }],
      ['meta', { title: 'mcp.notes__list.merge_pull_request', meta: named('notes__list__merge_pull_request') }],
      ['own', { ...opening.own('notes', 'list__merge_pull_request'), title: 'mcp.notes__list.merge_pull_request' }],
      ['envelope', { ...opening.envelope('althar', 'report_review'), title: 'althar_read_task' }],
      ['envelope', { ...opening.envelope('althar', 'report_review'), kind: 'execute' }],
      ['input', { ...opening.input('notes', 'list'), title: 'git push' }],
      ['by title', { title: 'mcp__notes__list', input: { server: 'github', tool: 'merge_pull_request' } }],
      ['by input', { ...opening['by input']('notes', 'list'), title: 'github: merge_pull_request' }],
    ]
    for (const [bridge, open] of cases)
      expect(
        heard(bridge, [open, idOnly]).map((call) => [call.changed, own(bridge, call)]),
        JSON.stringify(open),
      ).toEqual([
        [true, undefined],
        [true, undefined],
      ])
  })

  it('keeps the server Claude Code says for a retry by the id alone, changed or not', () => {
    const says = (name: string, source?: string): Said => ({ meta: { claudeCode: { mcpServer: { name, source } } } })
    const read = (messages: ReadonlyArray<Said>) =>
      heard('meta', messages).map((call) => [call.changed === true, personsCallOf(call)?.server, own('meta', call)])
    const althar = opening.meta('althar', 'report_review')
    expect(read([althar, says('althar', 'sdk'), idOnly]).slice(1)).toEqual([
      [false, 'althar', 'report_review'],
      [false, 'althar', 'report_review'],
    ])
    expect(read([opening.meta('notes', 'list'), says('github', 'user'), idOnly]).slice(1)).toEqual([
      [true, 'github', undefined],
      [true, 'github', undefined],
    ])
    // Said once without where it came from: that is kept from before, and heard once it is said.
    expect(read([althar, says('althar', 'sdk'), says('althar'), idOnly]).slice(1)).toEqual([
      [false, 'althar', 'report_review'],
      [false, 'althar', 'report_review'],
      [false, 'althar', 'report_review'],
    ])
    expect(read([althar, says('althar'), says('althar', 'project'), idOnly]).slice(1)).toEqual([
      [false, 'althar', undefined],
      [true, 'althar', undefined],
      [true, 'althar', undefined],
    ])
    expect(read([althar, says('althar', 'sdk'), says('althar'), says('althar', 'project')]).at(-1)).toEqual([true, 'althar', undefined])
    // The same name from somewhere else, and one server after another.
    expect(read([althar, says('althar', 'sdk'), says('althar', 'project'), idOnly]).slice(2)).toEqual([
      [true, 'althar', undefined],
      [true, 'althar', undefined],
    ])
  })
})

/*
 * What each supported bridge sends of one call, from its source: claude-agent-acp 0.119.2 (`tool-calls/renderer.js`,
 * `permissions/presentation.js`), codex-acp 2.18.0 (`McpToolReporter`, `CommandReporter`, `ElicitationReporter`), Althar's own
 * agent (`native/agent.ts`) and Antigravity's `agy_acp_server` 1.3.0. The last message of each is the request again by its id.
 */
describe('a call its agent only says more of', () => {
  const claude = (toolName: string) => ({ claudeCode: { toolName } })
  const served = (toolName: string, name: string, source: string) => ({ claudeCode: { toolName, mcpServer: { name, source } } })
  const merged = { server: 'github', tool: 'merge_pull_request', arguments: { number: 1 } }
  const controls: ReadonlyArray<readonly [string, Bridge, ReadonlyArray<Said>]> = [
    [
      'Claude Code, an MCP call whose input streams in, the input holding words of a call or a command of its own',
      'meta',
      [
        { title: 'notes: run', kind: 'other', input: {}, meta: claude('mcp__notes__run') },
        { title: 'notes: run', kind: 'other', input: { command: 'ls' }, meta: claude('mcp__notes__run') },
        { title: 'notes: run', kind: 'other', input: { command: 'ls', server: 'a', tool: 'b' }, meta: claude('mcp__notes__run') },
        {
          title: 'notes: run',
          kind: 'other',
          input: { command: 'ls', server: 'a', tool: 'b', all: true },
          meta: served('mcp__notes__run', 'notes', 'user'),
        },
        idOnly,
      ],
    ],
    ...(
      [
        ['git.hub', 'mcp__git_hub__merge'],
        ['claude.ai Linear (beta)', 'mcp__claude_ai_Linear_beta__merge'],
        ['plugin:tools:notes', 'mcp__plugin_tools_notes__merge'],
        ['a__b', 'mcp__a__b__merge'],
      ] as const
    ).map(
      ([name, toolName]) =>
        [
          `Claude Code, a server named ${name}`,
          'meta',
          [
            { title: 'Merge', kind: 'other', input: {}, meta: claude(toolName) },
            { title: 'Merge', kind: 'other', input: { number: 1 }, meta: served(toolName, name, 'user') },
            { title: 'Merge it now', kind: 'other', input: { number: 1 }, meta: claude(toolName) },
            { title: 'Merge: the last step', kind: 'other', input: { number: 1 }, meta: claude(toolName) },
            { title: toolName, kind: 'other', input: { number: 1 }, meta: claude(toolName) },
            // As the bridge titles it, parting the name where it first can, whatever its server's name holds.
            { title: toolName.slice(5).replace('__', ': '), kind: 'other', input: { number: 1 }, meta: served(toolName, name, 'user') },
            idOnly,
          ],
        ] as const,
    ),
    [
      'Claude Code, a command whose title and input fill in',
      'meta',
      [
        { title: 'Terminal', kind: 'execute', input: {}, meta: claude('Bash') },
        { title: 'mcp.notes.list --all', kind: 'execute', input: { command: 'mcp.notes.list --all' }, meta: claude('Bash') },
        { title: 'mcp.notes.list', kind: 'execute', input: { command: 'mcp.notes.list' } },
        idOnly,
      ],
    ],
    [
      'Codex, an MCP call asked about by its id and kind, then running and done',
      'input',
      [
        { title: 'github: merge_pull_request', kind: 'execute', input: merged, meta: { is_mcp_tool_call: true } },
        { kind: 'execute' },
        idOnly,
        { title: 'github: merge_pull_request', input: merged, meta: { is_mcp_tool_call: true } },
      ],
    ],
    [
      'Codex, a command titled by what it reads and asked about as the command',
      'input',
      [
        { title: "Read file 'a.txt'", kind: 'read', meta: {} },
        { title: 'cat a.txt', kind: 'execute', input: { command: 'cat a.txt', cwd: '/tmp' } },
        {
          title: 'https network access to example.com',
          kind: 'execute',
          input: { command: 'curl example.com', url: 'https://example.com' },
        },
        idOnly,
      ],
    ],
    [
      'Althar’s own agent, whose request says the call whole again',
      'own',
      [opening.own('notes', 'list'), opening.own('notes', 'list'), idOnly],
    ],
    ['Antigravity, the same', 'envelope', [opening.envelope('notes', 'list'), opening.envelope('notes', 'list'), idOnly]],
    [
      'an agent Althar doesn’t know, whose tool takes a command and is named beside it',
      'by title',
      [
        { title: 'mcp__notes__run', kind: 'other', input: { command: 'ls' } },
        { title: 'mcp__notes__run', kind: 'other', input: { command: 'ls' } },
        idOnly,
      ],
    ],
    [
      'an agent Althar doesn’t know, whose title is filled in after its input',
      'by input',
      [{ title: '', input: merged }, { title: 'github: merge_pull_request', kind: 'execute' }, idOnly],
    ],
  ]
  for (const [what, bridge, messages] of controls)
    it(`is never changed: ${what}`, () => {
      expect(heard(bridge, messages).map((call) => call.changed)).toEqual(messages.map(() => undefined))
    })
})

describe('a server’s tool given other arguments, or fewer places, than it had', () => {
  const given: Record<Bridge, (input: object) => unknown> = {
    meta: (input) => input,
    input: (input) => ({ server: 'notes', tool: 'list', arguments: input }),
    own: (input) => input,
    envelope: (input) => ({ arguments: input }),
    'by title': (input) => input,
    'by input': (input) => ({ server: 'notes', tool: 'list', arguments: input }),
  }
  const changed = (bridge: Bridge, messages: ReadonlyArray<Said>) => heard(bridge, messages).at(-1)!.changed
  for (const bridge of BRIDGES) {
    const opens = (input: object) => ({ ...opening[bridge]('notes', 'list'), input: given[bridge](input) })
    const gives = (input: object) => ({ input: given[bridge](input) })
    it(`is changed, though no request is open: ${bridge}`, () => {
      for (const input of [{ page: 2 }, { of: 'a', page: 2 }, { of: 'a' }, {}])
        expect([input, changed(bridge, [opens({ page: 1, of: 'a' }), gives(input)])]).toEqual([input, true])
      // One that adds to it is only its own going on where the bridge streams an input.
      expect(changed(bridge, [opens({ page: 1 }), gives({ page: 1, of: 'a' })])).toBe(bridge === 'meta' ? undefined : true)
      // The same again is no change.
      expect(changed(bridge, [opens({ page: 1 }), gives({ page: 1 }), idOnly])).toBeUndefined()
      const at = (...paths: ReadonlyArray<string>) => ({ locations: paths.map((path) => ({ path })) })
      expect(changed(bridge, [{ ...opens({}), ...at('a.md') }, at('b.md')])).toBe(true)
      expect(changed(bridge, [{ ...opens({}), ...at('a.md') }, at('a.md', 'b.md')])).toBeUndefined()
    })
  }
  it('is not where its arguments were empty before, nor for a command or a file of the agent’s own', () => {
    for (const bridge of ['input', 'envelope', 'by input'] as const)
      expect(changed(bridge, [opening[bridge]('notes', 'list'), { input: given[bridge]({ page: 1 }) }])).toBeUndefined()
    const bash = { title: 'Terminal', kind: 'execute', meta: { claudeCode: { toolName: 'Bash' } } } as const
    expect(changed('meta', [{ ...bash, input: { command: 'ls' } }, { input: { command: 'ls -a' } }, idOnly])).toBeUndefined()
  })
})

describe('arguments other than a request was shown', () => {
  const shown = { number: 1, method: { squash: true }, dry_run: true }
  it('are any of another value, or added, and any left out but where a bridge streams them', () => {
    for (const streamed of [true, false]) {
      const replaces = (now: unknown) => replacesArguments(shown, now, streamed)
      // The same, however its fields are ordered, and nothing said of them.
      expect(replaces({ dry_run: true, method: { squash: true }, number: 1 })).toBe(false)
      expect([replaces(undefined), replaces(null), replacesArguments(undefined, {}, streamed)]).toEqual([false, false, false])
      expect(replaces({ ...shown, number: 2 })).toBe(true)
      expect(replaces({ ...shown, method: { squash: false } })).toBe(true)
      expect(replaces({ ...shown, force: true })).toBe(true)
      expect(replacesArguments(undefined, { number: 1 }, streamed)).toBe(true)
      expect(replaces('number=2')).toBe(true)
      // By names every object answers to, left out or added.
      for (const name of ['constructor', 'toString', '__proto__']) {
        const given: unknown = JSON.parse(`{"${name}":"value"}`)
        expect([name, replacesArguments(given, {}, streamed)]).toEqual([name, !streamed])
        expect([name, replacesArguments({}, given, streamed)]).toEqual([name, true])
      }
      // Claude Code's bridge may ask before it has sent on the parts its input came in, each whole fields of it.
      expect([replaces({}), replaces({ number: 1 })]).toEqual(streamed ? [false, false] : [true, true])
      expect(replaces({ number: 2 })).toBe(true)
    }
  })
})
