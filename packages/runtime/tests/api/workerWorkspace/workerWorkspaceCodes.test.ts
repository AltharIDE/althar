import { join } from 'node:path'

import { newKey } from '@althar/transport-node'
import { afterEach, describe, expect, it } from 'vitest'

import { workerAuthority } from '../../../src/api/workerWorkspace/authority'
import { grantOnTheWire, workerCodeOf, workerCodeText, workerCodes, type WorkerGrant } from '../../../src/api/workerWorkspace/codes'
import { workerTestDirectory } from '../../support/workerTestFiles'

/*
 * The workspace's one-time codes (api/workerWorkspace/codes.ts), as the enrollment port answers them: what isn't an enrollment, a
 * code it never made or that ended, a worker the workspace couldn't take, and too many tries from one address.
 */

const workspaceId = `home_${'1'.repeat(32)}`
const grant: WorkerGrant = {
  workspaceId,
  workerId: 'worker',
  authority: 'authority',
  certificate: 'certificate',
  serverName: 'workspace',
  port: 1,
  addresses: [],
}
const encoded = (value: unknown) => `althar-worker1.${Buffer.from(JSON.stringify(value)).toString('base64url')}`

const open: Array<{ close: () => void }> = []
afterEach(() => {
  for (const codes of open.splice(0)) codes.close()
})

const codesAt = async (clock: { at: number }) => {
  const named: string[] = []
  const codes = workerCodes({
    workspaceId,
    authority: await workerAuthority(join(workerTestDirectory(), 'profile'), clock.at),
    port: 0,
    now: () => clock.at,
    enroll: (_key, name) => {
      if (name === 'refused') throw new Error('No project takes this worker.')
      named.push(name)
      return grant
    },
  })
  open.push(codes)
  const ask = (code: string, name?: string, from = '127.0.0.1') =>
    codes.answer(from, JSON.stringify({ token: workerCodeOf(code)?.token, publicKey: newKey().publicKey.toString('base64url'), name }))
  return { codes, named, ask }
}

describe('a one-time code', () => {
  it('is read only where it is one', () => {
    expect(workerCodeOf('althar-worker1.%%%')).toBeUndefined()
    expect(workerCodeOf(encoded(7))).toBeUndefined()
    expect(workerCodeOf(encoded(null))).toBeUndefined()
    expect(workerCodeOf(encoded({ workspaceId, addresses: [1], port: 1, authority: 'a', token: 't', expiresAt: 1 }))).toBeUndefined()
    expect(workerCodeOf(` ${encoded({ workspaceId, addresses: ['a:1'], port: 1, authority: 'a', token: 't', expiresAt: 1 })} `)).toEqual({
      workspaceId,
      addresses: ['a:1'],
      port: 1,
      authority: 'a',
      token: 't',
      expiresAt: 1,
    })
  })

  it('is read by the key every release writes its workspace’s id under, homeId, or by this one’s', () => {
    const said = { addresses: ['a:1'], port: 1, authority: 'a', token: 't', expiresAt: 1 }
    expect(workerCodeOf(encoded({ homeId: workspaceId, ...said }))).toEqual({ workspaceId, ...said })
    expect(workerCodeOf(encoded({ workspaceId, ...said }))).toEqual({ workspaceId, ...said })
  })

  it('is written, and its grant answered, as a host of any release reads them: the workspace’s id as homeId', () => {
    const code = { workspaceId, addresses: ['a:1'], port: 1, authority: 'a', token: 't', expiresAt: 1 }
    const text = workerCodeText(code)
    expect(JSON.parse(Buffer.from(text.slice('althar-worker1.'.length), 'base64url').toString('utf8'))).toEqual({
      homeId: workspaceId,
      addresses: ['a:1'],
      port: 1,
      authority: 'a',
      token: 't',
      expiresAt: 1,
    })
    expect(workerCodeOf(text)).toEqual(code)
    const { workspaceId: _id, ...rest } = grant
    expect(grantOnTheWire(grant)).toEqual({ homeId: workspaceId, ...rest })
  })

  it('refuses what isn’t an enrollment, or a code it never made', async () => {
    const { codes } = await codesAt({ at: 1_000 })
    expect(codes.answer('127.0.0.1', 'not json').status).toBe(400)
    expect(codes.answer('127.0.0.1', JSON.stringify({ token: 1, publicKey: 'key' })).status).toBe(400)
    expect(codes.answer('127.0.0.1', JSON.stringify({ token: 'never', publicKey: 'key' })).status).toBe(403)
  })

  it('names a worker as the code does where it says no name, and says why the workspace couldn’t take one', async () => {
    const { codes, named, ask } = await codesAt({ at: 1_000 })
    // A second code enrolls on the port the first opened.
    const first = await codes.make('   ')
    const refused = await codes.make('refused')
    expect(workerCodeOf(refused.code)?.port).toBe(workerCodeOf(first.code)?.port)
    expect(ask(first.code, ' ').status).toBe(200)
    expect(named).toEqual(['Worker'])
    expect(ask(refused.code)).toEqual({ status: 400, body: { message: 'No project takes this worker.' } })
  })

  it('says which worker joined with it, by an id of its own, for the window that asked for it', async () => {
    const clock = { at: 1_000 }
    const { codes, ask } = await codesAt(clock)
    const made = await codes.make('laptop')
    const other = await codes.make('laptop')
    expect(made.id).toMatch(/^[a-f0-9]{24}$/u)
    expect(made.id).not.toBe(other.id)
    // Not the token, which only the line carries.
    expect(made.code).not.toContain(made.id)
    expect(codes.joinedWith(grant.workerId)).toEqual([])
    expect(ask(made.code).status).toBe(200)
    expect(codes.joinedWith(grant.workerId)).toEqual([made.id])
    // The same worker, joining again with the second while the first is kept, as a dialog opened again asks it to: both.
    expect(ask(other.code).status).toBe(200)
    expect(codes.joinedWith(grant.workerId)).toEqual([made.id, other.id])
    // Forgotten with the code, once it is over.
    clock.at = made.expiresAt + 11 * 60_000
    await codes.make('laptop')
    expect(codes.joinedWith(grant.workerId)).toEqual([])
  })

  it('ends with its time, and the port closes once none waits', async () => {
    const clock = { at: 1_000 }
    const { codes, ask } = await codesAt(clock)
    const { code, expiresAt } = await codes.make('laptop')
    clock.at = expiresAt
    expect(ask(code).status).toBe(403)
    // A new code opens the port again.
    const again = await codes.make('laptop')
    expect(ask(again.code).status).toBe(200)
  })

  it('takes so many at once, and so many tries a minute from one address', async () => {
    const clock = { at: 1_000 }
    const { codes, ask } = await codesAt(clock)
    const made = []
    for (let one = 0; one < 16; one += 1) made.push(await codes.make('laptop'))
    await expect(codes.make('laptop')).rejects.toThrow(/Too many codes/)
    for (let tries = 0; tries < 30; tries += 1) codes.answer('10.0.0.9', 'not json')
    expect(ask(made[0]?.code ?? '', 'laptop', '10.0.0.9').status).toBe(429)
    expect(ask(made[0]?.code ?? '', 'laptop').status).toBe(200)
    clock.at += 61_000
    expect(codes.answer('10.0.0.9', 'not json').status).toBe(400)
  })

  it('counts so many addresses at once, one more waiting until a minute is over', async () => {
    const clock = { at: 1_000 }
    const { codes } = await codesAt(clock)
    for (let one = 0; one < 4096; one += 1) codes.answer(`2001:db8::${one.toString(16)}`, 'not json')
    expect(codes.answer('10.0.0.9', 'not json').status).toBe(429)
    expect(codes.answer('2001:db8::1', 'not json').status).toBe(400)
    clock.at += 61_000
    expect(codes.answer('10.0.0.9', 'not json').status).toBe(400)
  })
})
