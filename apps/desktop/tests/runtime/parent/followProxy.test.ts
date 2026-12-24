// @vitest-environment node
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'

import { describe, expect, it, vi } from 'vitest'

import { followProxy } from '../../../src/runtime/parent/followProxy'

describe('followProxy', () => {
  it('has this Node go by the proxy said, then by the next, then direct', async () => {
    const heard: Array<string> = []
    const named = async (name: string) => {
      const server = createServer((_, response) => response.end(name))
      server.on('connect', (request, socket) => {
        heard.push(`${name} ${request.url}`)
        socket.end('HTTP/1.1 502 Bad Gateway\r\n\r\n')
      })
      await new Promise<void>((listening) => server.listen(0, '127.0.0.1', listening))
      return { server, url: `http://127.0.0.1:${(server.address() as AddressInfo).port}` }
    }
    const [office, cafe] = [await named('office'), await named('cafe')]
    const hear = followProxy(false)
    const ask = () => fetch('https://cloud.outside.invalid/').catch(() => undefined)
    try {
      expect(hear({ type: 'proxy', http: null, https: office.url, bypass: 'localhost' })).toBe(true)
      await ask()
      hear({ type: 'proxy', http: null, https: cafe.url, bypass: '' })
      await ask()
      hear({ type: 'proxy', http: cafe.url, https: cafe.url, bypass: 'cloud.outside.invalid' })
      await ask()
      hear({ type: 'proxy', http: null, https: null, bypass: '' })
      await ask()
      expect(heard).toEqual(['office cloud.outside.invalid:443', 'cafe cloud.outside.invalid:443'])
    } finally {
      hear({ type: 'proxy', http: null, https: null, bypass: '' })
      office.server.close()
      cafe.server.close()
    }
  })

  it('leaves a Node that follows none as it is until one is said, and every other message', () => {
    const set = vi.fn()
    expect(followProxy(false, set)({ type: 'proxy', http: null, https: null, bypass: '' })).toBe(true)
    expect(followProxy(false, set)({ type: 'online', online: true })).toBe(false)
    expect(set).not.toHaveBeenCalled()
    followProxy(true, set)({ type: 'proxy', http: null, https: null, bypass: '' })
    expect(set).toHaveBeenCalledOnce()
  })
})
