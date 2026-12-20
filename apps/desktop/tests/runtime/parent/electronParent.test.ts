// @vitest-environment node
import { EventEmitter } from 'node:events'

import { describe, expect, it } from 'vitest'

import type { AppNet } from '../../../src/runtime/appFetch'
import { electronParent, type ParentPort } from '../../../src/runtime/parent/electronParent'
import type { ParentClient } from '../../../src/runtime/parent/parent'

/*
 * Electron's main process as the runtime's parent, as it always was: messages over the parent port, each client's port
 * handed over with the `connect` that carries it, and code hosts called over Electron's own network.
 */

/** A parent port as Electron's utility process has one: what main posts arrives as `message`, with any ports. */
const parentPort = () => {
  const emitter = new EventEmitter()
  const posted: Array<unknown> = []
  const port: ParentPort = {
    on: (event, listener) => void emitter.on(event, listener),
    postMessage: (message) => void posted.push(message),
  }
  return { port, posted, main: (data: unknown, ports: ReadonlyArray<unknown> = []) => emitter.emit('message', { data, ports }) }
}

/** A MessagePortMain, as far as the runtime's end uses one. */
const messagePort = () => Object.assign(new EventEmitter(), { postMessage: () => {}, start: () => {} })

describe('Electron’s main process as the runtime’s parent', () => {
  it('hands over each client’s port with its role, and everything else as main said it', () => {
    const { port, posted, main } = parentPort()
    const parent = electronParent(port)
    const said: Array<unknown> = []
    const clients: Array<ParentClient> = []
    parent.listen({ said: (message) => void said.push(message), client: (client) => void clients.push(client) })
    main({ type: 'connect' }, [messagePort()])
    main({ type: 'connect', role: 'internal' }, [messagePort()])
    main({ type: 'first-screen' })
    // A `connect` without its port is nobody's connection.
    main({ type: 'connect' })
    parent.post({ type: 'runtime-ready' })
    expect(clients.map((client) => client.role)).toEqual(['window', 'internal'])
    expect(said).toEqual([{ type: 'first-screen' }, { type: 'connect' }])
    expect(posted).toEqual([{ type: 'runtime-ready' }])
  })

  it('calls code hosts over Electron’s network, loaded once, as it is first called', async () => {
    let loaded = 0
    const net: AppNet = { fetch: async (input) => new Response(`fetched ${input}`), request: () => Promise.reject() as never }
    const parent = electronParent(parentPort().port, async () => {
      loaded += 1
      return net
    })
    expect(loaded).toBe(0)
    expect(await (await parent.fetch('https://example.test/a')).text()).toBe('fetched https://example.test/a')
    expect(await (await parent.fetch('https://example.test/b')).text()).toBe('fetched https://example.test/b')
    expect(loaded).toBe(1)
  })
})
