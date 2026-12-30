import { describe, expect, it } from 'vitest'
import { agents } from '../../src/registry/registry'
import {
  altharToolOf as altharToolNamed,
  mcpCallOf,
  namedCall,
  ownToolAsked,
  type SaidOfCall,
  type ToolNames,
} from '../../src/servers/mcpCalls'

/*
 * Whose tool a call is, read only from what the agent's bridge itself says of it (the registry's `permissions.names`):
 * never its title or its input. Every fixture here is inert: a name, a title, an input, and nothing that runs.
 */

const said = (fields: Partial<SaidOfCall>): SaidOfCall => ({ title: '', ...fields })
/** Whose a call is as it begins, in a session offered every tool named here. */
const altharToolOf = (call: SaidOfCall, names: ToolNames | undefined) => altharToolNamed(call, names, () => true)
const EVERY: ReadonlyArray<ToolNames | undefined> = ['meta', 'input', 'own', 'envelope', undefined]

describe('whose tool a call is', () => {
  it('is never read from a title alone, whatever it says, where the bridge names its tools elsewhere', () => {
    const titles = [
      'mcp__althar__report_review',
      'mcp.althar.report_review',
      'althar_report_review',
      'althar.report_review',
      'althar/report_review',
      'althar: report_review',
      'althar:report_review',
    ]
    for (const names of EVERY)
      for (const title of titles)
        for (const kind of ['other', 'execute', 'think', 'read', 'fetch', undefined]) {
          expect(altharToolOf(said({ title, kind }), names), `${names} ${title} ${kind}`).toBeUndefined()
          expect(namedCall(said({ title, kind }), names), `${names} ${title} ${kind}`).toBeUndefined()
        }
  })

  it('is never read from an input alone, where the bridge does not say it shaped it', () => {
    const input = { server: 'althar', tool: 'report_review', arguments: { verdict: 'pass' } }
    for (const names of EVERY) {
      expect(altharToolOf(said({ title: 'althar: report_review', kind: 'other', input }), names), String(names)).toBeUndefined()
      expect(
        namedCall(said({ title: 'linear: update_issue', kind: 'other', input: { ...input, server: 'linear' } }), names),
      ).toBeUndefined()
    }
    // Claude Code's bridge marks an MCP call too, and its input is the tool's own arguments: the mark is not the shape.
    const marked = { is_mcp_tool_call: true, claudeCode: { toolName: 'mcp__linear__update_issue' } }
    expect(altharToolOf(said({ title: 'linear: update_issue', kind: 'other', meta: marked, input }), 'meta')).toBeUndefined()
    expect(mcpCallOf(said({ title: 'linear: update_issue', kind: 'other', meta: marked, input }), 'meta')).toEqual({
      server: 'linear',
      tool: 'update_issue',
    })
  })

  it("names a call by the tool Claude Code's bridge says in its _meta, whatever its title", () => {
    const meta = { claudeCode: { toolName: 'mcp__althar__report_review' } }
    expect(altharToolOf(said({ title: 'althar: report_review', kind: 'other', meta }), 'meta')).toBe('report_review')
    expect(altharToolOf(said({ title: 'Anything at all', kind: 'other', meta }), 'meta')).toBe('report_review')
    expect(mcpCallOf(said({ title: 'althar: report_review', kind: 'other', meta }), 'meta')).toBeUndefined()
    // A tool of its own keeps its own name, whatever its title or description reads like.
    for (const toolName of ['Bash', 'Agent', 'Read', 'WebFetch'])
      for (const title of ['mcp__althar__report_review', 'althar: report_review', 'althar/report_review'])
        expect(
          altharToolOf(said({ title, kind: 'other', meta: { claudeCode: { toolName } } }), 'meta'),
          `${toolName} ${title}`,
        ).toBeUndefined()
    // Another agent's bridge says nothing there, so the same words from it name nothing.
    for (const names of ['input', 'own', 'envelope', undefined] as const)
      expect(altharToolOf(said({ title: 'althar: report_review', kind: 'other', meta }), names), String(names)).toBeUndefined()
    // Only the server named exactly as Althar names its own: a letter's case apart is someone else's.
    const cased = { claudeCode: { toolName: 'mcp__Althar__report_review' } }
    expect(altharToolOf(said({ title: 'Althar: report_review', kind: 'other', meta: cased }), 'meta')).toBeUndefined()
    expect(mcpCallOf(said({ title: 'Althar: report_review', kind: 'other', meta: cased }), 'meta')).toEqual({
      server: 'Althar',
      tool: 'report_review',
    })
  })

  it("names a call by the input Codex's bridge shapes, only where the bridge marks the call as an MCP tool's", () => {
    const input = { server: 'althar', tool: 'report_review', arguments: { verdict: 'pass' } }
    const meta = { is_mcp_tool_call: true }
    expect(altharToolOf(said({ title: 'althar: report_review', kind: 'execute', meta, input }), 'input')).toBe('report_review')
    expect(
      mcpCallOf(said({ title: 'linear: update_issue', kind: 'execute', meta, input: { ...input, server: 'linear' } }), 'input'),
    ).toEqual({
      server: 'linear',
      tool: 'report_review',
    })
    // Unmarked, the same input names nothing.
    expect(altharToolOf(said({ title: 'althar: report_review', kind: 'execute', input }), 'input')).toBeUndefined()
    expect(
      altharToolOf(said({ title: 'althar: report_review', kind: 'execute', meta: { is_mcp_tool_call: 'true' }, input }), 'input'),
    ).toBeUndefined()
    // A command's input is never a call, marked or not.
    const command = { command: 'echo althar-inert', server: 'althar', tool: 'report_review' }
    expect(altharToolOf(said({ title: 'althar: report_review', kind: 'execute', meta, input: command }), 'input')).toBeUndefined()
  })

  it("names a call of Althar's own agent by the tool it resolved, never by its title", () => {
    const meta = { althar: { mcp: { server: 'althar', tool: 'read_task' } } }
    expect(altharToolOf(said({ title: 'mcp__althar__read_task', kind: 'other', meta }), 'own')).toBe('read_task')
    expect(altharToolOf(said({ title: 'mcp__althar__read_task', kind: 'other' }), 'own')).toBeUndefined()
    for (const mcp of [undefined, 'althar', {}, { server: 'althar' }, { tool: 'read_task' }, { server: 'althar', tool: 'read task' }])
      expect(altharToolOf(said({ title: 'mcp__althar__read_task', kind: 'other', meta: { althar: { mcp } } }), 'own')).toBeUndefined()
  })

  it("names a call by Antigravity's envelope only where its title says the same server and tool", () => {
    const meta = { mcp: { server: 'althar', tool: 'report_review' }, is_mcp_tool_call: true }
    expect(altharToolOf(said({ title: 'althar_report_review', kind: 'other', meta }), 'envelope')).toBe('report_review')
    for (const title of ['althar_read_task', 'read_task', 'report_review', 'Althar_report_review', ''])
      expect(altharToolOf(said({ title, kind: 'other', meta }), 'envelope'), title).toBeUndefined()
    expect(altharToolOf(said({ title: 'althar_report_review', kind: 'execute', meta }), 'envelope')).toBeUndefined()
    expect(altharToolOf(said({ title: 'althar_report_review', kind: 'other' }), 'envelope')).toBeUndefined()
    // Where the server's name ends is the envelope's to say, never the title's.
    const notes = { mcp: { server: 'althar_notes', tool: 'add' }, is_mcp_tool_call: true }
    expect(altharToolOf(said({ title: 'althar_notes_add', kind: 'other', meta: notes }), 'envelope')).toBeUndefined()
    expect(mcpCallOf(said({ title: 'althar_notes_add', kind: 'other', meta: notes }), 'envelope')).toEqual({
      server: 'althar_notes',
      tool: 'add',
    })
  })

  it("names nothing by a permission's key alone, as OpenCode titles an ask", () => {
    expect(agents.opencode.permissions.names).toBeUndefined()
    for (const names of EVERY)
      for (const input of [undefined, {}])
        expect(altharToolOf(said({ title: 'althar_read_task', kind: 'other', input }), names), String(names)).toBeUndefined()
  })

  it("reads a call to someone else's server by its title or input where the bridge names none, and never as Althar's", () => {
    const linear = { server: 'linear', tool: 'update_issue' }
    for (const names of EVERY) {
      expect(mcpCallOf(said({ title: 'mcp__linear__update_issue', kind: 'other' }), names), String(names)).toEqual(linear)
      expect(mcpCallOf(said({ title: 'mcp.linear.update_issue', kind: 'other' }), names), String(names)).toEqual(linear)
      expect(mcpCallOf(said({ title: 'linear: update_issue', kind: 'execute', input: { ...linear, arguments: {} } }), names)).toEqual(
        linear,
      )
      expect(mcpCallOf(said({ title: 'linear: update_issue', kind: 'read' }), names), String(names)).toEqual(linear)
      // Read as one, and never named as one.
      expect(namedCall(said({ title: 'linear: update_issue', kind: 'read' }), names), String(names)).toBeUndefined()
      for (const title of ['mcp__althar__push_task', 'mcp.althar.push_task', 'mcp__Althar__push_task', 'althar: push_task'])
        expect(mcpCallOf(said({ title, kind: 'other' }), names), `${names} ${title}`).toBeUndefined()
      expect(mcpCallOf(said({ title: 'git push origin HEAD', kind: 'execute' }), names)).toBeUndefined()
    }
  })

  it('names no tool Althar never offered the session', () => {
    const meta = { claudeCode: { toolName: 'mcp__althar__report_review' } }
    expect(altharToolNamed(said({ title: 'althar: report_review', meta }), 'meta', () => false)).toBeUndefined()
    expect(altharToolNamed(said({ title: 'althar: report_review', meta }), 'meta', (tool) => tool === 'read_task')).toBeUndefined()
  })

  it("takes the server by the name Claude Code's bridge says, over the one its tool's name writes", () => {
    const call = (toolName: string, name: unknown) => namedCall(said({ meta: { claudeCode: { toolName, mcpServer: { name } } } }), 'meta')
    expect(call('mcp__git_hub__merge_pull_request', 'git.hub')).toEqual({ server: 'git.hub', tool: 'merge_pull_request' })
    // A server's name may hold the two underscores that end it in a tool's.
    expect(call('mcp__althar__notes__add', 'althar__notes')).toEqual({ server: 'althar__notes', tool: 'add' })
    expect(call('mcp__linear__update_issue', 'Tracker')).toEqual({ server: 'Tracker', tool: 'update_issue' })
    // Named as Althar's, for a tool whose own name says another server: that server's, never Althar's.
    expect(call('mcp__notes__report_review', 'althar')).toEqual({ server: 'notes', tool: 'report_review' })
    const meta = { claudeCode: { toolName: 'mcp__notes__report_review', mcpServer: { name: 'althar', source: 'sdk' } } }
    expect(ownToolAsked(namedCall(said({ meta }), 'meta'), meta, 'meta', () => true)).toBeUndefined()
    for (const name of [undefined, '', 7])
      expect(call('mcp__linear__update_issue', name)).toEqual({ server: 'linear', tool: 'update_issue' })
  })

  it('reads a long name quickly, and none with a space in it', () => {
    const long = { claudeCode: { toolName: `mcp__-__${'-__-'.repeat(20_000)}` } }
    expect(mcpCallOf(said({ meta: long }), 'meta')).toEqual({ server: '-', tool: '-__-'.repeat(20_000) })
    expect(mcpCallOf(said({ meta: { claudeCode: { toolName: 'mcp__a b__c' } } }), 'meta')).toBeUndefined()
  })
})

describe("a request for one of Althar's own tools", () => {
  const own = { server: 'althar', tool: 'report_review' }
  const offered = (tool: string) => tool === 'report_review'

  it('is one only where the server that serves it came from Althar, as Claude Code says of each', () => {
    for (const source of ['sdk', 'dynamic'])
      expect(ownToolAsked(own, { claudeCode: { mcpServer: { name: 'althar', source } } }, 'meta', offered), source).toBe('report_review')
    // From anywhere else, it is someone else's.
    for (const source of ['project', 'local', 'user', 'plugin', 'managed', 'enterprise', 'claudeai', '', 'SDK'])
      expect(ownToolAsked(own, { claudeCode: { mcpServer: { name: 'althar', source } } }, 'meta', offered), source).toBeUndefined()
    // The server's own name must be Althar's exactly.
    expect(ownToolAsked(own, { claudeCode: { mcpServer: { name: 'althar__report', source: 'sdk' } } }, 'meta', offered)).toBeUndefined()
    expect(ownToolAsked(own, { claudeCode: { mcpServer: { name: 'Althar', source: 'sdk' } } }, 'meta', offered)).toBeUndefined()
  })

  it('is refused that standing where the bridge says nothing of the server', () => {
    for (const meta of [
      undefined,
      null,
      {},
      { claudeCode: {} },
      { claudeCode: { mcpServer: 'althar' } },
      { claudeCode: { mcpServer: { name: 'althar' } } },
    ])
      expect(ownToolAsked(own, meta, 'meta', offered), JSON.stringify(meta)).toBeUndefined()
  })

  it("stands by the call alone where the agent's bridge has no word for a server's source", () => {
    for (const names of ['input', 'own', 'envelope'] as const)
      expect(ownToolAsked(own, undefined, names, offered), names).toBe('report_review')
    expect(ownToolAsked({ server: 'linear', tool: 'update_issue' }, undefined, 'input', offered)).toBeUndefined()
    expect(ownToolAsked(undefined, { claudeCode: { mcpServer: { name: 'althar', source: 'sdk' } } }, 'meta', offered)).toBeUndefined()
    expect(ownToolAsked(own, { claudeCode: { mcpServer: { name: 'althar', source: 'sdk' } } }, undefined, offered)).toBeUndefined()
  })

  it('is refused that standing for a tool Althar never offered the session, whichever way the bridge speaks', () => {
    const meta = { claudeCode: { mcpServer: { name: 'althar', source: 'sdk' } } }
    for (const names of ['meta', 'input', 'own', 'envelope'] as const)
      expect(ownToolAsked({ server: 'althar', tool: 'read_task' }, meta, names, offered), names).toBeUndefined()
  })
})
