// @vitest-environment node
import { describe, expect, it } from 'vitest'

import { type PipeFetch, pipeFetch } from '../../../src/runtime/parent/pipeFetch'

/*
 * The runtime's calls to code hosts and trackers, made by the native app over the pipe: what each end says, with the app
 * played here. The app's own half is held to the same in apps/native, shell/src/runtime/fetching.rs.
 */

type Said = Record<string, unknown> & { readonly type: string; readonly requestId: string }

/** The runtime's end, with what it said to the app; `next` waits for the next message of a type. */
const pipe = () => {
  const said: Array<Said> = []
  const waiting: Array<() => void> = []
  const calls: PipeFetch = pipeFetch((message) => {
    said.push(message as Said)
    for (const wake of waiting.splice(0)) wake()
  })
  const next = async (type: string): Promise<Said> => {
    for (;;) {
      const at = said.findIndex((one) => one.type === type)
      if (at >= 0) return said.splice(at, 1)[0]!
      await new Promise<void>((wake) => waiting.push(wake))
    }
  }
  return { ...calls, said, next }
}

const base64 = (text: string) => Buffer.from(text).toString('base64')
const settled = () => new Promise((resolve) => setImmediate(resolve))

describe('a call made by the native app', () => {
  it('is asked for as it was made, and answered with its status, headers and body', async () => {
    const { fetch, heard, next } = pipe()
    const answering = fetch('https://api.github.com/user', {
      headers: { authorization: 'Bearer token', 'If-None-Match': 'a' },
      redirect: 'manual',
    })
    const { requestId, ...asked } = await next('fetch')
    expect(asked).toEqual({
      type: 'fetch',
      url: 'https://api.github.com/user',
      method: 'GET',
      headers: [
        ['authorization', 'Bearer token'],
        ['if-none-match', 'a'],
      ],
      redirect: 'manual',
      body: false,
    })
    heard({
      type: 'fetch-head',
      requestId,
      status: 200,
      statusText: 'OK',
      url: 'https://api.github.com/user',
      headers: [
        ['link', '<a>'],
        ['link', '<b>'],
      ],
    })
    const answer = await answering
    expect([answer.status, answer.statusText, answer.headers.get('link'), answer.url]).toEqual([
      200,
      'OK',
      '<a>, <b>',
      'https://api.github.com/user',
    ])
    heard({ type: 'fetch-piece', requestId, piece: base64('{"login":') })
    heard({ type: 'fetch-piece', requestId, piece: base64('"ada"}') })
    heard({ type: 'fetch-end', requestId })
    expect(await answer.json()).toEqual({ login: 'ada' })
  })

  it('has no body where its status has none', async () => {
    const { fetch, heard, next } = pipe()
    const answering = fetch('https://api.github.com/user')
    const { requestId } = await next('fetch')
    heard({ type: 'fetch-head', requestId, status: 304, statusText: 'Not Modified', headers: [] })
    heard({ type: 'fetch-end', requestId })
    expect((await answering).body).toBeNull()
  })

  it('fails alone where a Response can’t be made of its answer', async () => {
    const { fetch, heard, next } = pipe()
    const answering = fetch('https://api.github.com/user')
    const { requestId } = await next('fetch')
    expect(heard({ type: 'fetch-head', requestId, status: 999, statusText: 'No', headers: [] })).toBe(true)
    await expect(answering).rejects.toThrow(RangeError)
    expect((await next('fetch-cancel')).requestId).toBe(requestId)
  })

  it('takes a large answer a piece at a time, saying so of each', async () => {
    const { fetch, heard, next, said } = pipe()
    const answering = fetch('https://api.github.com/log')
    const { requestId } = await next('fetch')
    heard({ type: 'fetch-head', requestId, status: 200, statusText: 'OK', headers: [] })
    const reader = (await answering).body!.getReader()
    for (const one of ['a', 'b', 'c']) heard({ type: 'fetch-piece', requestId, piece: base64(one) })
    await settled()
    // Nothing is taken before it is read, so the app sends no more than it may.
    expect(said).toEqual([])
    for (const one of ['a', 'b', 'c']) expect(Buffer.from((await reader.read()).value!).toString()).toBe(one)
    expect(said).toEqual(Array(3).fill({ type: 'fetch-more', requestId }))
    heard({ type: 'fetch-end', requestId })
    expect((await reader.read()).done).toBe(true)
  })

  it('sends a large body in pieces, a few ahead of what the app has taken, then says it is whole', async () => {
    const { fetch, heard, next, said } = pipe()
    const body = Buffer.alloc(10 * 128 * 1024 + 5, 'upload')
    void fetch('https://gitlab.com/uploads', { method: 'POST', body })
    const { requestId, body: has } = await next('fetch')
    expect(has).toBe(true)
    expect(said.map((one) => one.type)).toEqual(Array(8).fill('fetch-body'))
    for (let taken = 0; taken < 3; taken++) heard({ type: 'fetch-more', requestId })
    expect(said.map((one) => one.type)).toEqual([...Array(11).fill('fetch-body'), 'fetch-sent'])
    const pieces = said.filter((one) => one.type === 'fetch-body').map((one) => Buffer.from(String(one.piece), 'base64'))
    expect(Buffer.concat(pieces).equals(body)).toBe(true)
  })

  it('is called off at once with its signal’s reason, before it is answered and while it is read', async () => {
    const { fetch, heard, next } = pipe()
    const before = new AbortController()
    const waiting = fetch('https://api.github.com/a', { signal: before.signal })
    const first = await next('fetch')
    before.abort(new Error('No longer wanted'))
    await expect(waiting).rejects.toThrow('No longer wanted')
    expect((await next('fetch-cancel')).requestId).toBe(first.requestId)

    const during = new AbortController()
    const answering = fetch('https://api.github.com/b', { signal: during.signal })
    const { requestId } = await next('fetch')
    heard({ type: 'fetch-head', requestId, status: 200, statusText: 'OK', headers: [] })
    const text = (await answering).text()
    during.abort(new Error('Too slow'))
    await expect(text).rejects.toThrow('Too slow')
    expect((await next('fetch-cancel')).requestId).toBe(requestId)
    // What the app had on its way for it is nobody's.
    expect(heard({ type: 'fetch-piece', requestId, piece: base64('late') })).toBe(true)

    const never = new AbortController()
    never.abort(new Error('Over already'))
    await expect(fetch('https://api.github.com/c', { signal: never.signal })).rejects.toThrow('Over already')
  })

  it('tells the app where its reader left the answer unread', async () => {
    const { fetch, heard, next } = pipe()
    const answering = fetch('https://api.github.com/log')
    const { requestId } = await next('fetch')
    heard({ type: 'fetch-head', requestId, status: 200, statusText: 'OK', headers: [] })
    await (await answering).body!.cancel()
    expect((await next('fetch-cancel')).requestId).toBe(requestId)
  })

  it('fails as Node’s own does, with its code in its cause, before an answer and in the middle of one', async () => {
    const { fetch, heard, next } = pipe()
    const refused = fetch('https://gitlab.company.example/')
    const first = await next('fetch')
    heard({ type: 'fetch-failed', requestId: first.requestId, message: 'getaddrinfo', code: 'ENOTFOUND' })
    const error = await refused.catch((failed: unknown) => failed)
    expect(String(error)).toBe('TypeError: fetch failed')
    expect((error as Error).cause).toMatchObject({ code: 'ENOTFOUND', message: 'getaddrinfo' })

    const answering = fetch('https://gitlab.company.example/')
    const { requestId } = await next('fetch')
    heard({ type: 'fetch-head', requestId, status: 200, statusText: 'OK', headers: [] })
    const text = (await answering).text()
    heard({ type: 'fetch-failed', requestId, message: 'reset', code: 'ECONNRESET' })
    expect(((await text.catch((failed: unknown) => failed)) as Error).cause).toMatchObject({ code: 'ECONNRESET' })
  })

  it('ends with the app, and none begins after', async () => {
    const { fetch, closed, next } = pipe()
    const waiting = fetch('https://api.github.com/')
    await next('fetch')
    closed()
    await expect(waiting).rejects.toThrow('fetch failed')
    await expect(fetch('https://api.github.com/')).rejects.toThrow('fetch failed')
  })

  it('leaves what isn’t of a call to the runtime', () => {
    const { heard } = pipe()
    for (const message of [{ type: 'first-screen' }, { type: 'sealed', requestId: 'fetch-1' }, null, 'fetch-more'])
      expect(heard(message)).toBe(false)
  })
})
