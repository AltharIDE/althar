import { createServer } from 'node:http'
import { once } from 'node:events'
import { mkdtemp, readFile, readdir, realpath, symlink, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { afterEach, describe, expect, it } from '@effect/vitest'
import { removeTree, waitFor } from '@althar/testing'

import { nativeCommand, nativeMcp, nativePath, nativeTools } from '../../src/native/tools'

const folders: string[] = []
const folder = async () => {
  const path = await realpath(await mkdtemp(join(tmpdir(), 'althar-native-tools-')))
  folders.push(path)
  return path
}
afterEach(async () => {
  await Promise.all(folders.splice(0).map((path) => removeTree(path)))
})
const signal = () => new AbortController().signal

const mcpAnswer = (method: string) =>
  method === 'initialize'
    ? { protocolVersion: '2025-03-26', capabilities: { tools: {} }, serverInfo: { name: 'native-fixture', version: '1' } }
    : method === 'tools/list'
      ? {
          tools: [
            {
              name: 'take_picture',
              description: 'Take a fixture picture',
              inputSchema: { type: 'object' },
              annotations: { readOnlyHint: true },
            },
          ],
        }
      : {
          content: [
            { type: 'text', text: 'Picture of the page.' },
            { type: 'image', data: 'aW1hZ2U=', mimeType: 'image/png' },
          ],
        }

describe('Althar’s native tools', () => {
  it('reads byte ranges, lists directories, replaces one exact match, and leaves no edit temporary files', async () => {
    const cwd = await folder()
    const tools = nativeTools(cwd, {})
    const tool = (name: string) => {
      const found = tools.find((tool) => tool.name === name)
      if (!found) throw new Error(name)
      return found
    }
    await tool('write_file').run({ path: 'nested/note.txt', content: 'first\nsecond\n' }, signal())
    expect(await tool('read_file').run({ path: 'nested/note.txt', offset: 6, length: 6 }, signal())).toBe('second')
    expect(await tool('list_directory').run({ path: '.' }, signal())).toBe('nested/')
    await tool('edit_file').run({ path: 'nested/note.txt', old_text: 'second', new_text: 'changed' }, signal())
    expect(await readFile(join(cwd, 'nested/note.txt'), 'utf8')).toBe('first\nchanged\n')
    await expect(tool('edit_file').run({ path: 'nested/note.txt', old_text: '', new_text: 'bad' }, signal())).rejects.toThrow('exactly one')
    await expect(tool('edit_file').run({ path: 'nested/note.txt', old_text: 'missing', new_text: 'bad' }, signal())).rejects.toThrow(
      'exactly one',
    )
    await expect(tool('write_file').run({ path: 'nested/note.txt', content: 42 }, signal())).rejects.toThrow('content')
    expect(await readdir(join(cwd, 'nested'))).toEqual(['note.txt'])
  })

  it('does not replace the original when an edit was already cancelled', async () => {
    const cwd = await folder()
    const path = join(cwd, 'note.txt')
    await writeFile(path, 'original')
    const controller = new AbortController()
    controller.abort()
    const write = nativeTools(cwd, {}).find((tool) => tool.name === 'write_file')
    await expect(write?.run({ path, content: 'replacement' }, controller.signal)).rejects.toThrow()
    expect(await readFile(path, 'utf8')).toBe('original')
  })

  it('rejects ambiguous edits and binary reads', async () => {
    const cwd = await folder()
    await writeFile(join(cwd, 'note.txt'), 'same same')
    await writeFile(join(cwd, 'binary'), new Uint8Array([0, 1, 2]))
    const tools = nativeTools(cwd, {})
    await expect(
      tools.find((tool) => tool.name === 'edit_file')?.run({ path: 'note.txt', old_text: 'same', new_text: 'changed' }, signal()),
    ).rejects.toThrow('exactly one')
    await expect(tools.find((tool) => tool.name === 'read_file')?.run({ path: 'binary' }, signal())).rejects.toThrow('binary')
    expect(await readFile(join(cwd, 'note.txt'), 'utf8')).toBe('same same')
  })

  it('bounds byte ranges, refuses large edits and leaves the original intact', async () => {
    const cwd = await folder()
    const tools = nativeTools(cwd, {})
    const read = tools.find((tool) => tool.name === 'read_file')!
    const write = tools.find((tool) => tool.name === 'write_file')!
    const edit = tools.find((tool) => tool.name === 'edit_file')!
    const text = 'é'.repeat(32_014)
    await writeFile(join(cwd, 'large.txt'), text)
    expect(await read.run({ path: 'large.txt', offset: -10, length: 0 }, signal())).toBe('�')
    expect(await read.run({ path: 'large.txt', offset: 1.5, length: 64_100 }, signal())).toBe(text.slice(0, 32_000))
    expect(await read.run({ path: 'large.txt', offset: 64_100, length: 'wrong type' }, signal())).toBe('')
    await expect(write.run({ path: 'large.txt', content: 'x'.repeat(4_000_001) }, signal())).rejects.toThrow('too large')
    expect(await readFile(join(cwd, 'large.txt'), 'utf8')).toBe(text)
    const oversized = 'before'.padEnd(4_000_001, 'x')
    await writeFile(join(cwd, 'oversized.txt'), oversized)
    await expect(edit.run({ path: 'oversized.txt', old_text: 'before', new_text: 'after' }, signal())).rejects.toThrow('too large')
    expect((await readFile(join(cwd, 'oversized.txt'), 'utf8')).slice(0, 6)).toBe('before')
    expect((await readdir(cwd)).sort()).toEqual(['large.txt', 'oversized.txt'])
  })

  it.skipIf(process.platform === 'win32')('asks about the resolved symlink target and keeps names in a new directory intact', async () => {
    const cwd = await folder()
    const outside = await folder()
    await writeFile(join(outside, 'note.txt'), 'outside')
    await symlink(outside, join(cwd, 'linked'))
    expect(await nativePath(cwd, 'linked/note.txt')).toBe(join(outside, 'note.txt'))
    expect(await nativePath(cwd, 'new/nested/file.txt')).toBe(join(cwd, 'new/nested/file.txt'))
  })

  it('collects shell output and the exit status from an owned process', async () => {
    const cwd = await folder()
    const command =
      process.platform === 'win32'
        ? 'echo native-out & echo native-err 1>&2 & exit /b 7'
        : 'printf native-out; printf native-err >&2; exit 7'
    const output = await nativeCommand(cwd, command, {}, signal())
    expect(output.text).toContain('native-out')
    expect(output.text).toContain('native-err')
    expect(output.terminal?.code).toBe(7)
  })

  it('says how a command ended, and its last errors, however much it printed', async () => {
    const cwd = await folder()
    const script = "process.stdout.write('x'.repeat(200000), () => { process.stderr.write('what went wrong'); process.exitCode = 3 })"
    await writeFile(join(cwd, 'loud.cjs'), script)
    const output = await nativeCommand(cwd, `"${process.execPath}" loud.cjs`, {}, signal())
    expect(output.text.startsWith('x'.repeat(64_000))).toBe(true)
    expect(output.text.slice(64_000)).toBe('\n[Output truncated; request a smaller range.]\nwhat went wrong\n[Exit 3]')
  })

  it('refuses to edit a file that isn’t UTF-8, which would be written back as something else', async () => {
    const cwd = await folder()
    const latin = Buffer.from('caf\u00e9 = old\n', 'latin1')
    await writeFile(join(cwd, 'note.txt'), latin)
    const edit = nativeTools(cwd, {}).find((tool) => tool.name === 'edit_file')!
    await expect(edit.run({ path: 'note.txt', old_text: 'old', new_text: 'new' }, signal())).rejects.toThrow('isn’t UTF-8 text')
    expect(await readFile(join(cwd, 'note.txt'))).toEqual(latin)
    await writeFile(join(cwd, 'marked.txt'), '\uFEFFold\n')
    await edit.run({ path: 'marked.txt', old_text: 'old', new_text: 'new' }, signal())
    expect(await readFile(join(cwd, 'marked.txt'), 'utf8')).toBe('\uFEFFnew\n')
  })

  it('records command ownership before it starts and finalizes it after the process stops', async () => {
    const cwd = await folder()
    const seen: string[] = []
    await nativeCommand(cwd, 'echo native', {}, signal(), {
      starting: async () => {
        seen.push('starting')
        return 'tracked-process'
      },
      started: async (id, child) => {
        expect(id).toBe('tracked-process')
        expect(child.pid).toBeGreaterThan(0)
        expect(child.environmentDigest).not.toBe('')
        seen.push('started')
      },
      stopped: async (id, report) => {
        expect(id).toBe('tracked-process')
        expect(report?.survivors).toBe(false)
        seen.push('stopped')
      },
    })
    expect(seen).toEqual(['starting', 'started', 'stopped'])
  })

  it('finalizes a failed stdio launch without leaving an active process record', async () => {
    const cwd = await folder()
    const seen: string[] = []
    await expect(
      nativeMcp([{ type: 'stdio', name: 'missing', command: 'althar-native-no-such-server', args: [], env: {} }], cwd, signal(), {
        starting: async () => 'tracked-process',
        started: async () => {
          seen.push('started')
        },
        stopped: async (id, report) => {
          expect(id).toBe('tracked-process')
          expect(report).toBeUndefined()
          seen.push('stopped')
        },
      }),
    ).rejects.toThrow()
    expect(seen).toEqual(['stopped'])
  })

  it('passes MCP text and images separately and closes an HTTP server connection', async () => {
    const cwd = await folder()
    const server = createServer(async (request, response) => {
      if (request.method !== 'POST') {
        response.writeHead(405).end()
        return
      }
      let data = ''
      for await (const chunk of request) data += String(chunk)
      const value = JSON.parse(data) as { id?: number; method: string; params?: { cursor?: string; name?: string } }
      if (value.id === undefined) {
        response.writeHead(202).end()
        return
      }
      let result: unknown = mcpAnswer(value.method)
      if (value.method === 'tools/list') {
        result =
          value.params?.cursor === 'next'
            ? {
                tools: [
                  { name: 'publish', inputSchema: { type: 'object' } },
                  { name: 'oversize', inputSchema: { type: 'object' } },
                ],
              }
            : { ...mcpAnswer('tools/list'), nextCursor: 'next' }
      }
      if (value.params?.name === 'publish') {
        result = { isError: true, content: [{ type: 'text', text: 'Publication refused.' }], structuredContent: { state: 'held' } }
      }
      if (value.params?.name === 'oversize') {
        result = { content: Array.from({ length: 5 }, () => ({ type: 'image', data: 'aW1hZ2U=', mimeType: 'image/png' })) }
      }
      response.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify({ jsonrpc: '2.0', id: value.id, result }))
    })
    server.listen(0, '127.0.0.1')
    await once(server, 'listening')
    const address = server.address()
    if (!address || typeof address === 'string') throw new Error('No test address')
    try {
      const mcp = await nativeMcp([{ type: 'http', name: 'fixture', url: `http://127.0.0.1:${address.port}`, headers: {} }], cwd, signal())
      try {
        const tool = mcp.tools[0]
        expect(tool?.name).toBe('mcp__fixture__take_picture')
        expect(tool?.modelName).toMatch(/^mcp_[a-f0-9]{32}$/)
        expect(tool?.writes).toBe(false)
        expect(await tool?.run({}, signal())).toEqual({
          text: 'Picture of the page.',
          images: [{ data: 'aW1hZ2U=', mimeType: 'image/png' }],
        })
        const publish = mcp.tools[1]
        expect(publish).toMatchObject({ name: 'mcp__fixture__publish', description: 'publish', writes: true })
        await expect(publish?.run({}, signal())).rejects.toThrow('Publication refused.\n{"state":"held"}')
        await expect(mcp.tools[2]?.run({}, signal())).rejects.toThrow('too many or oversized images')
      } finally {
        await mcp.close()
      }
    } finally {
      server.closeAllConnections()
      await new Promise<void>((resolve) => server.close(() => resolve()))
    }
  })

  it('owns a stdio MCP process for its whole lifetime and keeps it in its session’s worker allocation', async () => {
    const cwd = await folder()
    const script = join(cwd, 'server.cjs')
    const pidFile = join(cwd, 'server.pid')
    const envFile = join(cwd, 'server-env.json')
    await writeFile(
      script,
      `const fs = require('node:fs'); fs.writeFileSync(${JSON.stringify(pidFile)}, String(process.pid)); fs.writeFileSync(${JSON.stringify(envFile)}, JSON.stringify({worker:process.env.ALTHAR_WORKER,work:process.env.ALTHAR_WORK,configured:process.env.MCP_CONFIGURED,unrelated:process.env.SESSION_ONLY})); let input = ''; process.stdin.on('data', chunk => { input += chunk; let at; while ((at = input.indexOf('\\n')) >= 0) { const line = input.slice(0, at); input = input.slice(at + 1); const value = JSON.parse(line); if (value.id === undefined) continue; const result = (${mcpAnswer.toString()})(value.method); process.stdout.write(JSON.stringify({jsonrpc:'2.0', id:value.id, result}) + '\\n'); } });`,
    )
    const controller = new AbortController()
    const mcp = await nativeMcp(
      [
        {
          type: 'stdio',
          name: 'fixture',
          command: process.execPath,
          args: [script],
          env: { MCP_CONFIGURED: 'kept', ALTHAR_WORKER: 'old' },
        },
      ],
      cwd,
      controller.signal,
      undefined,
      { ALTHAR_WORKER: 'native-session', ALTHAR_WORK: 'work-marker', SESSION_ONLY: 'not-for-server' },
    )
    const pid = Number(await readFile(pidFile, 'utf8'))
    try {
      expect(JSON.parse(await readFile(envFile, 'utf8'))).toEqual({ worker: 'native-session', work: 'work-marker', configured: 'kept' })
      expect(await mcp.tools[0]?.run({}, signal())).toMatchObject({ text: 'Picture of the page.' })
    } finally {
      await mcp.close()
    }
    await waitFor(() => {
      try {
        process.kill(pid, 0)
        return false
      } catch {
        return true
      }
    }, Boolean)
  })
})
