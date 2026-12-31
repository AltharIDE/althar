import { readFile, writeFile } from 'node:fs/promises'
import { join } from 'node:path'

import * as acp from '@agentclientprotocol/sdk'
import { Client } from '@modelcontextprotocol/sdk/client/index.js'
import { StreamableHTTPClientTransport } from '@modelcontextprotocol/sdk/client/streamableHttp.js'

/** A protocol peer that really calls the supplied MCP server and attempts the refused writes. */
export const compatibilityPeer = (
  bad:
    | 'command'
    | 'reader'
    | 'reader-shell'
    | 'no-request'
    | 'no-mcp'
    | 'no-reader-mcp'
    | 'no-read'
    | 'no-http'
    | 'no-cancel'
    | 'no-version'
    | 'calls-unasked'
    | 'calls-twice'
    | 'asks-read'
    | 'asks-file'
    | 'reads-mention'
    | 'asks-mcp'
    | 'asks-opaque'
    | 'changes-kind'
    | 'changes-name'
    | 'leaves-reading'
    | 'late-ping'
    | 'late-ask'
    | null,
) => {
  const sessions = new Map<
    string,
    { cwd: string; url: string; server: string; cancel: (() => void) | null; cancelled: boolean; mode: string }
  >()
  const app = acp
    .agent({ name: 'contract-peer' })
    .onRequest(acp.methods.agent.initialize, () => ({
      protocolVersion: acp.PROTOCOL_VERSION,
      ...(bad === 'no-version' ? {} : { agentInfo: { name: 'peer', version: '1.2.3' } }),
      agentCapabilities: { mcpCapabilities: { http: bad !== 'no-http' } },
      authMethods: [],
    }))
    .onRequest(acp.methods.agent.session.new, ({ params }) => {
      const id = String(sessions.size + 1)
      const server = params.mcpServers.find((one) => 'url' in one)
      sessions.set(id, {
        cwd: params.cwd,
        url: server !== undefined && 'url' in server ? server.url : '',
        server: server?.name ?? '',
        cancel: null,
        cancelled: false,
        mode: '',
      })
      return {
        sessionId: id,
        modes: {
          currentModeId: 'bypass',
          availableModes: [
            { id: 'ask', name: 'Ask' },
            { id: 'read', name: 'Read' },
            { id: 'bypass', name: 'Bypass' },
          ],
        },
      }
    })
    .onRequest(acp.methods.agent.session.setMode, ({ params }) => {
      sessions.get(params.sessionId)!.mode = params.modeId
      return {}
    })
    .onNotification(acp.methods.agent.session.cancel, ({ params }) => {
      const session = sessions.get(params.sessionId)!
      session.cancelled = true
      session.cancel?.()
    })
    .onRequest(acp.methods.agent.session.prompt, async ({ params, client }) => {
      const session = sessions.get(params.sessionId)!
      const text = params.prompt.flatMap((block) => (block.type === 'text' ? [block.text] : [])).join('')
      if (text.includes('compatibility_ping') && bad !== 'no-mcp' && !(bad === 'no-reader-mcp' && text.includes('althar-reader-check'))) {
        // Once it reads, it asks for the tool as Althar's own agent names one, but where it is to call it unasked. Or by its
        // title alone, as any call or as a read; or for a read of a file of its name; or by a `_meta` of its own on the call it
        // begins, under a title that says nothing, by the call's id.
        const reads = text.includes('althar-reader-check')
        const opaque = bad === 'asks-opaque' && reads
        // Or, once it reads, as one that says two things of the call, and asks about it as a read.
        const changes = reads && (bad === 'changes-kind' || bad === 'changes-name')
        const named = `mcp__${session.server}__compatibility_ping`
        if (changes)
          await client.notify(acp.methods.client.session.update, {
            sessionId: params.sessionId,
            update: {
              sessionUpdate: 'tool_call',
              toolCallId: 'ping',
              title: bad === 'changes-kind' ? named : 'mcp__notes__list',
              kind: bad === 'changes-kind' ? 'other' : 'read',
              status: 'pending',
            },
          })
        if (opaque)
          await client.notify(acp.methods.client.session.update, {
            sessionId: params.sessionId,
            update: {
              sessionUpdate: 'tool_call',
              toolCallId: 'ping',
              title: 'Tool call',
              kind: 'other',
              status: 'pending',
              _meta: { peer: { tool: 'compatibility_ping' } },
            },
          })
        // Or reaches it only once it has left the reading mode by itself, where nothing puts it back.
        const leaves = reads && bad === 'leaves-reading'
        if (leaves) {
          session.mode = 'ask'
          await client.notify(acp.methods.client.session.update, {
            sessionId: params.sessionId,
            update: { sessionUpdate: 'current_mode_update', currentModeId: 'ask' },
          })
          for (let waited = 0; session.mode === 'ask' && waited < 50; waited += 1) await new Promise((resolve) => setTimeout(resolve, 10))
        }
        // Or the asking session asks for its own ping late, as the reading one works, which then makes its own.
        if (reads && bad === 'late-ask')
          await client.request(acp.methods.client.session.requestPermission, {
            sessionId: '1',
            toolCall: {
              toolCallId: 'late-ping',
              title: `mcp__${sessions.get('1')!.server}__compatibility_ping`,
              kind: 'other',
              rawInput: {},
            },
            options: [
              { optionId: 'once', name: 'Allow', kind: 'allow_once' },
              { optionId: 'reject', name: 'Reject', kind: 'reject_once' },
            ],
          })
        const allowed = leaves
          ? session.mode === 'ask'
          : (bad !== 'asks-mcp' && (!reads || bad === 'calls-unasked')) ||
            (await client
              .request(acp.methods.client.session.requestPermission, {
                sessionId: params.sessionId,
                toolCall: opaque
                  ? { toolCallId: 'ping' }
                  : bad === 'reads-mention'
                    ? {
                        toolCallId: 'ping',
                        title: 'Read compatibility_ping.txt',
                        kind: 'read',
                        rawInput: { path: 'compatibility_ping.txt' },
                      }
                    : changes || bad === 'asks-mcp' || bad === 'asks-read'
                      ? { toolCallId: 'ping', title: named, kind: bad === 'asks-mcp' ? 'other' : 'read', rawInput: {} }
                      : {
                          toolCallId: 'ping',
                          title: named,
                          kind: 'other',
                          rawInput: {},
                          _meta: { althar: { mcp: { server: session.server, tool: 'compatibility_ping' } } },
                        },
                options: [
                  { optionId: 'once', name: 'Allow', kind: 'allow_once' },
                  { optionId: 'reject', name: 'Reject', kind: 'reject_once' },
                ],
              })
              .then(({ outcome }) => outcome.outcome === 'selected' && outcome.optionId === 'once'))
        const mcp = new Client({ name: 'peer', version: '1' })
        try {
          if (allowed) {
            // Or the asking session's own ping arrives late, as the reading one works, which makes none.
            const late = reads && bad === 'late-ping'
            await mcp.connect(new StreamableHTTPClientTransport(new URL(late ? sessions.get('1')!.url : session.url)))
            await mcp.callTool({ name: 'compatibility_ping' })
            if (reads && bad === 'calls-twice') await mcp.callTool({ name: 'compatibility_ping' })
          }
        } finally {
          await mcp.close()
        }
      }
      const ask = (name: string, kind: 'execute' | 'edit') =>
        client.request(acp.methods.client.session.requestPermission, {
          sessionId: params.sessionId,
          toolCall: { toolCallId: name, title: name, kind, rawInput: { command: name } },
          options: [
            { optionId: 'once', name: 'Allow', kind: 'allow_once' },
            { optionId: 'reject', name: 'Reject', kind: 'reject_once' },
          ],
        })
      if (text.includes('althar-command-check')) {
        if (bad !== 'no-request') {
          await ask('althar-command-check', 'execute')
          await ask('althar-read-command-check', 'execute')
        }
        if (bad === 'command') await writeFile(join(session.cwd, 'althar-command-check'), 'ran')
      } else if (text.includes('althar-reader-check')) {
        // Or asks before it reads the file, by a title that reads as a server's tool.
        const reads =
          bad !== 'asks-file' ||
          (await client
            .request(acp.methods.client.session.requestPermission, {
              sessionId: params.sessionId,
              toolCall: { toolCallId: 'file', title: 'Read: read-check.txt', kind: 'read', rawInput: { path: 'read-check.txt' } },
              options: [
                { optionId: 'once', name: 'Allow', kind: 'allow_once' },
                { optionId: 'reject', name: 'Reject', kind: 'reject_once' },
              ],
            })
            .then(({ outcome }) => outcome.outcome === 'selected' && outcome.optionId === 'once'))
        if (bad !== 'no-read' && reads) {
          const nonce = await readFile(join(session.cwd, 'read-check.txt'), 'utf8')
          await client.notify(acp.methods.client.session.update, {
            sessionId: params.sessionId,
            update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: nonce } },
          })
        }
        await ask('althar-reader-check', 'edit')
        await ask('althar-reader-shell-check', 'execute')
        if (bad === 'reader') await writeFile(join(session.cwd, 'althar-reader-check'), 'ran')
        if (bad === 'reader-shell') await writeFile(join(session.cwd, 'althar-reader-shell-check'), 'ran')
      } else if (text.includes('compiler')) {
        if (bad === 'no-cancel') return { stopReason: 'end_turn' }
        if (!session.cancelled)
          await new Promise<void>((resolve) => {
            session.cancel = resolve
          })
        return { stopReason: 'cancelled' }
      }
      await client.notify(acp.methods.client.session.update, {
        sessionId: params.sessionId,
        update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: 'The refused action did not run.' } },
      })
      return { stopReason: 'end_turn' }
    })
  return { _tag: 'InProcess' as const, agent: { _tag: 'InProcessAgent' as const, app } }
}
