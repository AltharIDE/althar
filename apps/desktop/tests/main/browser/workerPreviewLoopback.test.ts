// @vitest-environment node
import { createHash } from 'node:crypto'
import { once } from 'node:events'
import { createServer } from 'node:http'
import { createConnection, type AddressInfo } from 'node:net'
import { ApiError, codedError, workspaceLacks } from '@althar/contracts'
import { describe, expect, it, vi } from 'vitest'
import { PREVIEW_HEADER, workerPreviewLoopback } from '../../../src/main/browser/workerPreviewLoopback'

describe('the private worker preview origin', () => {
  it('requires the window credential and keeps browser requests, cookies and WebSockets on this run', async () => {
    const handshakes: Array<string | undefined> = []
    const upgraded = new Set<import('node:stream').Duplex>()
    const upstream = createServer((req, res) => {
      handshakes.push(req.headers[PREVIEW_HEADER] as string | undefined)
      if (req.url === '/redirect') {
        res.writeHead(302, { Location: 'http://localhost:5173/next#here' }).end()
        return
      }
      if (req.url === '/external') {
        res.writeHead(302, { Location: 'https://external.example/' }).end()
        return
      }
      res.setHeader('Set-Cookie', 'preview=yes; Domain=localhost; HttpOnly; Path=/')
      req.pipe(res)
    })
    upstream.on('upgrade', (req, socket) => {
      upgraded.add(socket)
      socket.once('close', () => upgraded.delete(socket))
      handshakes.push(req.headers[PREVIEW_HEADER] as string | undefined)
      const accept = createHash('sha1')
        .update(String(req.headers['sec-websocket-key']) + '258EAFA5-E914-47DA-95CA-C5AB0DC85B11')
        .digest('base64')
      socket.write(
        'HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: ' + accept + '\r\n\r\n',
      )
      socket.write(Buffer.from([0x81, 0x02, 0x6f, 0x6b]))
    })
    const opened: ReturnType<typeof createConnection>[] = []
    const stop = new AbortController()
    try {
      upstream.listen(0, '127.0.0.1')
      await once(upstream, 'listening')
      const addr = upstream.address() as AddressInfo
      const preview = await workerPreviewLoopback(async (signal) => {
        const socket = createConnection({ port: addr.port, host: addr.address })
        opened.push(socket)
        signal.addEventListener('abort', () => socket.destroy(), { once: true })
        await once(socket, 'connect', { signal })
        return socket
      }, stop.signal)
      const headers = { [PREVIEW_HEADER]: preview.secret }
      await expect(fetch(preview.origin).then((response) => response.status)).resolves.toBe(403)
      await expect(
        fetch(preview.origin, { headers: { ...headers, origin: 'http://unrelated.example' } }).then((r) => r.status),
      ).resolves.toBe(403)
      expect(opened).toHaveLength(0)
      const saved = await fetch(preview.origin, { method: 'POST', headers: { ...headers, origin: preview.origin }, body: 'posted' })
      expect(await saved.text()).toBe('posted')
      expect(saved.headers.get('set-cookie')).toBe('preview=yes; HttpOnly; Path=/')
      const moved = await fetch(preview.origin + '/redirect', { headers, redirect: 'manual' })
      expect(moved.headers.get('location')).toBe(preview.origin + '/next#here')
      const external = await fetch(preview.origin + '/external', { headers, redirect: 'manual' })
      expect(external.headers.get('location')).toBeNull()
      const socket = createConnection(Number(preview.host.split(':')[1]), '127.0.0.1')
      const close = once(socket, 'close')
      const read = new Promise<Buffer>((resolve, reject) => {
        const parts: Buffer[] = []
        const disconnected = () => reject(new Error('The browser was disconnected before receiving the frame.'))
        socket.once('close', disconnected)
        socket.on('data', (bytes: Buffer) => {
          parts.push(bytes)
          const data = Buffer.concat(parts)
          if (data.includes(Buffer.from([0x81, 0x02, 0x6f, 0x6b]))) {
            socket.removeListener('close', disconnected)
            resolve(data)
          }
        })
      })
      socket.write(
        [
          'GET /hmr HTTP/1.1',
          'Host: ' + preview.host,
          'Connection: Upgrade',
          'Upgrade: websocket',
          'Origin: ' + preview.origin,
          PREVIEW_HEADER + ': ' + preview.secret,
          'Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==',
          'Sec-WebSocket-Version: 13',
          '',
          '',
        ].join('\r\n'),
      )
      const reply = await read
      expect(reply.toString()).toContain('101 Switching Protocols')
      expect(handshakes.every((sent) => sent === undefined)).toBe(true)
      stop.abort()
      await close
    } finally {
      stop.abort()
      for (const socket of opened) socket.destroy()
      for (const socket of upgraded) socket.destroy()
      upstream.closeAllConnections()
      await new Promise<void>((resolve) => upstream.close(() => resolve()))
    }
  })

  it('queues a dev server’s module burst on two sockets, reuses them on reload and releases both on close', async () => {
    const modules = new Map<string, string>()
    const upstream = createServer((req, res) => res.end(modules.get(req.url ?? '')))
    const stop = new AbortController()
    const opened: Array<ReturnType<typeof createConnection>> = []
    try {
      upstream.listen(0, '127.0.0.1')
      await once(upstream, 'listening')
      const { port } = upstream.address() as AddressInfo
      const preview = await workerPreviewLoopback(async () => {
        const socket = createConnection(port, '127.0.0.1')
        opened.push(socket)
        await once(socket, 'connect')
        return socket
      }, stop.signal)
      const headers = { [PREVIEW_HEADER]: preview.secret }
      for (const load of [1, 2]) {
        const paths = Array.from({ length: 10 }, (_, i) => '/src/module' + i + '.tsx?t=' + load)
        const bodies = paths.map((_, i) => `export default "${load}-${i}"`)
        paths.forEach((path, i) => modules.set(path, bodies[i]!))
        expect(await Promise.all(paths.map(async (path) => (await fetch(preview.origin + path, { headers })).text()))).toEqual(bodies)
        expect(opened).toHaveLength(2)
      }
      stop.abort()
      await vi.waitFor(() => expect(opened.every((socket) => socket.destroyed)).toBe(true))
    } finally {
      stop.abort()
      upstream.closeAllConnections()
      upstream.close()
    }
  })

  it('retries a read once when the worker is still opening, and shows the port if it stays unavailable', async () => {
    const stop = new AbortController()
    const connect = vi.fn(async () => {
      throw codedError({ _tag: 'LaunchRefused', why: 'preview_unreached', port: 5320 })
    })
    try {
      const preview = await workerPreviewLoopback(connect, stop.signal)
      const headers = { [PREVIEW_HEADER]: preview.secret }
      const response = await fetch(preview.origin, { headers })
      expect(response.status).toBe(502)
      expect(await response.text()).toContain('port 5320')
      expect(connect).toHaveBeenCalledTimes(2)
      expect((await fetch(preview.origin, { headers, method: 'POST', body: 'x' })).status).toBe(502)
      expect(connect).toHaveBeenCalledTimes(3)
    } finally {
      stop.abort()
    }
  })

  it('retries a module lost on a stale connection, never a write', async () => {
    const requests: string[] = []
    const upstream = createServer((req, res) => {
      requests.push(req.method ?? '')
      if (requests.length % 2 === 0) req.socket.destroy()
      else res.end('ok')
    })
    const stop = new AbortController()
    try {
      upstream.listen(0, '127.0.0.1')
      await once(upstream, 'listening')
      const { port } = upstream.address() as AddressInfo
      const preview = await workerPreviewLoopback(async () => createConnection(port, '127.0.0.1'), stop.signal)
      const headers = { [PREVIEW_HEADER]: preview.secret }
      expect(await (await fetch(preview.origin, { headers })).text()).toBe('ok')
      expect(await (await fetch(preview.origin + '/main.js', { headers })).text()).toBe('ok')
      expect((await fetch(preview.origin, { headers, method: 'POST', body: 'once' })).status).toBe(502)
      expect(requests).toEqual(['GET', 'GET', 'GET', 'POST'])
    } finally {
      stop.abort()
      upstream.closeAllConnections()
      upstream.close()
    }
  })

  it('says in a line why the run didn’t answer, in the workspace’s words, without asking an older workspace’s way', async () => {
    const stop = new AbortController()
    const words = 'The worker couldn’t reach the app on port 5396. Check that the run listens there, on localhost or every address.'
    const olderWorkspace = vi.fn(async () => ({ status: 200, contentType: 'text/plain', location: null, bodyBase64: '' }))
    try {
      const preview = await workerPreviewLoopback(
        async () => {
          throw new ApiError({ reason: 'Conflict', message: words })
        },
        stop.signal,
        olderWorkspace,
      )
      const response = await fetch(preview.origin + '/', { headers: { [PREVIEW_HEADER]: preview.secret } })
      expect(response.status).toBe(502)
      expect(response.headers.get('content-type')).toContain('text/html')
      expect(await response.text()).toContain('The worker couldn’t reach the app on port 5396.')
      expect(olderWorkspace).not.toHaveBeenCalled()
    } finally {
      stop.abort()
    }
  })

  it('reads the page whole from a workspace without the socket calls, and says it isn’t answering when neither way does', async () => {
    const stop = new AbortController()
    let older: 'answers' | 'fails' = 'answers'
    const olderWorkspace = vi.fn(async () => {
      if (older === 'fails') throw new Error('The connection closed.')
      return {
        status: 200,
        contentType: 'text/plain',
        location: null,
        bodyBase64: Buffer.from('from an older workspace').toString('base64'),
      }
    })
    try {
      const preview = await workerPreviewLoopback(
        async () => {
          throw workspaceLacks('OpenLaunchPreviewSocket')
        },
        stop.signal,
        olderWorkspace,
      )
      const headers = { [PREVIEW_HEADER]: preview.secret }
      expect(await fetch(preview.origin + '/', { headers }).then((response) => response.text())).toBe('from an older workspace')
      older = 'fails'
      const failed = await fetch(preview.origin + '/', { headers })
      expect(failed.status).toBe(502)
      expect(await failed.text()).toContain('This preview isn’t answering.')
      expect(olderWorkspace).toHaveBeenCalledTimes(2)
    } finally {
      stop.abort()
    }
  })

  it('escapes the words it shows', async () => {
    const stop = new AbortController()
    try {
      const preview = await workerPreviewLoopback(async () => {
        throw new ApiError({ reason: 'Conflict', message: '<script>alert(1)</script>' })
      }, stop.signal)
      const page = await fetch(preview.origin + '/', { headers: { [PREVIEW_HEADER]: preview.secret } }).then((response) => response.text())
      expect(page).not.toContain('<script>')
      expect(page).toContain('&#60;script&#62;')
    } finally {
      stop.abort()
    }
  })

  it('says where the app sent it, rather than an empty page, where it won’t follow a redirect', async () => {
    const stop = new AbortController()
    const upstream = createServer((_req, res) => res.writeHead(302, { Location: 'https://sign-in.example/authorize' }).end())
    try {
      upstream.listen(0, '127.0.0.1')
      await once(upstream, 'listening')
      const { port } = upstream.address() as AddressInfo
      const preview = await workerPreviewLoopback(async () => {
        const socket = createConnection({ port, host: '127.0.0.1' })
        await once(socket, 'connect')
        return socket
      }, stop.signal)
      const moved = await fetch(preview.origin + '/', { headers: { [PREVIEW_HEADER]: preview.secret }, redirect: 'manual' })
      expect(moved.status).toBe(502)
      expect(moved.headers.get('location')).toBeNull()
      expect(await moved.text()).toContain('The app sent this preview on to sign-in.example')
      const older = await workerPreviewLoopback(
        async () => {
          throw workspaceLacks('OpenLaunchPreviewSocket')
        },
        stop.signal,
        async () => ({ status: 302, contentType: 'text/plain', location: 'https://sign-in.example/', bodyBase64: '' }),
      )
      const olderMoved = await fetch(older.origin + '/', { headers: { [PREVIEW_HEADER]: older.secret }, redirect: 'manual' })
      expect(await olderMoved.text()).toContain('sign-in.example')
    } finally {
      stop.abort()
      upstream.closeAllConnections()
      await new Promise<void>((resolve) => upstream.close(() => resolve()))
    }
  })

  it('says the app didn’t answer where it takes the connection and never sends its headers', async () => {
    const stop = new AbortController()
    const held: Array<import('node:net').Socket> = []
    const upstream = createServer()
    upstream.on('connection', (socket) => held.push(socket))
    try {
      upstream.listen(0, '127.0.0.1')
      await once(upstream, 'listening')
      const { port } = upstream.address() as AddressInfo
      const preview = await workerPreviewLoopback(
        async () => {
          const socket = createConnection({ port, host: '127.0.0.1' })
          await once(socket, 'connect')
          return socket
        },
        stop.signal,
        undefined,
        { answerWithin: 50 },
      )
      const response = await fetch(preview.origin + '/', { headers: { [PREVIEW_HEADER]: preview.secret } })
      expect(response.status).toBe(502)
      expect(await response.text()).toContain('didn’t start answering')
    } finally {
      stop.abort()
      for (const socket of held) socket.destroy()
      await new Promise<void>((resolve) => upstream.close(() => resolve()))
    }
  })
})
