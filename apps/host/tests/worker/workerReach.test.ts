import { mkdtempSync, readFileSync, realpathSync } from 'node:fs'
import { createSecureServer, type Http2SecureServer } from 'node:http2'
import { type AddressInfo, createServer, type Server } from 'node:net'
import { tmpdir, type NetworkInterfaceInfo } from 'node:os'
import { join } from 'node:path'

import { removeTreeSync } from '@althar/testing'
import { describe, expect, it, onTestFinished } from 'vitest'

import { workerCertificates } from '../../../../packages/worker-protocol/integration/workerCertificates'
import {
  addressParts,
  workspaceDial,
  inTailnet,
  ownNetwork,
  reachWorkspace,
  resultOf,
  tcpDial,
  unreachableWords,
  type Dial,
} from '../../src/worker/workerReach'

/*
 * Whether a worker reaches its workspace (apps/host/src/worker/workerReach.ts): each address tried, what came back said by kind,
 * its own network with Tailscale or not, and the words that say why and what to do. Addresses are dialled by a stand-in,
 * but for one real connection on this computer.
 */

const failing =
  (codes: Record<string, string | undefined>): Dial =>
  async (host) => {
    const code = codes[host]
    if (code !== undefined) throw Object.assign(new Error(code), { code })
  }

const v4 = (address: string, internal = false): NetworkInterfaceInfo => ({
  address,
  netmask: '255.255.255.0',
  family: 'IPv4',
  mac: '00:00:00:00:00:00',
  internal,
  cidr: `${address}/24`,
})
const v6 = (address: string, scopeid = 0): NetworkInterfaceInfo => ({
  address,
  netmask: 'ffff:ffff:ffff:ffff::',
  family: 'IPv6',
  mac: '00:00:00:00:00:00',
  internal: false,
  cidr: `${address}/64`,
  scopeid,
})

describe('what an address gave back', () => {
  it('reads each system code as its kind', () => {
    expect(resultOf({ code: 'ECONNREFUSED' })).toBe('refused')
    expect(resultOf({ code: 'ETIMEDOUT' })).toBe('no-answer')
    for (const code of ['EHOSTUNREACH', 'ENETUNREACH', 'EADDRNOTAVAIL']) expect(resultOf({ code })).toBe('no-route')
    for (const code of ['ENOTFOUND', 'EAI_AGAIN', 'EAI_NONAME']) expect(resultOf({ code })).toBe('no-name')
    expect(resultOf({ code: 'ECONNRESET' })).toBe('failed')
    expect(resultOf(new Error('no code'))).toBe('failed')
    expect(resultOf('not an error')).toBe('failed')
  })

  it('splits host and port, an IPv6 host out of its brackets, and refuses what isn’t one', () => {
    expect(addressParts('192.168.1.24:6770')).toEqual({ host: '192.168.1.24', port: 6770 })
    expect(addressParts('[fd00::2]:6770')).toEqual({ host: 'fd00::2', port: 6770 })
    expect(addressParts('mac.local:6770')).toEqual({ host: 'mac.local', port: 6770 })
    expect(addressParts('mac.local')).toBeUndefined()
    expect(addressParts(':6770')).toBeUndefined()
    expect(addressParts('mac.local:0')).toBeUndefined()
    expect(addressParts('mac.local:99999')).toBeUndefined()
  })
})

describe('trying the workspace’s addresses', () => {
  it('tries each at once and says what each gave back, in order', async () => {
    const dialled: string[] = []
    const dial: Dial = async (host, port, timeout) => {
      dialled.push(`${host}:${port}:${timeout}`)
      await failing({ '192.168.1.24': 'ETIMEDOUT', 'mac.local': 'ENOTFOUND', 'fd00::2': 'EHOSTUNREACH' })(host, port, timeout)
    }
    expect(
      await reachWorkspace(['192.168.1.24:6770', '100.88.12.7:6770', 'mac.local:6770', '[fd00::2]:6770', 'nonsense'], { dial }),
    ).toEqual([
      { address: '192.168.1.24:6770', result: 'no-answer' },
      { address: '100.88.12.7:6770', result: 'answered' },
      { address: 'mac.local:6770', result: 'no-name' },
      { address: '[fd00::2]:6770', result: 'no-route' },
      { address: 'nonsense', result: 'failed' },
    ])
    expect(dialled).toEqual(['192.168.1.24:6770:5000', '100.88.12.7:6770:5000', 'mac.local:6770:5000', 'fd00::2:6770:5000'])
  })

  it('connects for real where something listens, and hears a refusal where nothing does', async () => {
    const server = createServer((socket) => socket.destroy())
    await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve))
    const port = (server.address() as { port: number }).port
    await new Promise<void>((resolve) => server.close(() => resolve()))
    const open = createServer((socket) => socket.destroy())
    await new Promise<void>((resolve) => open.listen(0, '127.0.0.1', resolve))
    try {
      const listening = (open.address() as { port: number }).port
      await expect(tcpDial('127.0.0.1', listening, 5_000)).resolves.toBeUndefined()
      expect(await reachWorkspace([`127.0.0.1:${listening}`, `127.0.0.1:${port}`])).toEqual([
        { address: `127.0.0.1:${listening}`, result: 'answered' },
        { address: `127.0.0.1:${port}`, result: 'refused' },
      ])
    } finally {
      await new Promise<void>((resolve) => open.close(() => resolve()))
    }
  })
})

describe('its own network', () => {
  it('lists the addresses another could reach, IPv4 first, and sees Tailscale by its range or its interface', () => {
    expect(
      ownNetwork({
        lo: [v4('127.0.0.1', true)],
        eth0: [v4('10.0.4.17'), v6('fe80::1', 2), v6('2001:db8::5')],
      }),
    ).toEqual({ addresses: ['10.0.4.17', '2001:db8::5'], tailscale: false })
    expect(ownNetwork({ eth0: [v4('10.0.4.17')], utun3: [v4('100.101.2.3')] })).toEqual({
      addresses: ['10.0.4.17', '100.101.2.3'],
      tailscale: true,
    })
    expect(ownNetwork({ tailscale0: [v6('fd7a:115c:a1e0::1')], eth0: undefined }).tailscale).toBe(true)
    expect(ownNetwork({ tailscale0: [v4('127.0.0.2', true)] }).tailscale).toBe(false)
    expect(ownNetwork().addresses).toBeInstanceOf(Array)
  })

  it('knows Tailscale’s range', () => {
    expect(inTailnet('100.64.0.1')).toBe(true)
    expect(inTailnet('100.127.255.254')).toBe(true)
    expect(inTailnet('100.128.0.1')).toBe(false)
    expect(inTailnet('100.63.0.1')).toBe(false)
    expect(inTailnet('mac.local')).toBe(false)
  })
})

describe('why, in words', () => {
  const tried = [
    { address: '192.168.1.24:6770', result: 'no-answer' },
    { address: '100.88.12.7:6770', result: 'no-route' },
    { address: 'mac.local:6770', result: 'no-name' },
  ] as const

  it('names each address and what it gave, where this machine is, and what to do', () => {
    expect(unreachableWords(tried, { addresses: ['10.0.4.17'], tailscale: false })).toBe(
      'Can’t reach the workspace: 192.168.1.24:6770 didn’t answer, 100.88.12.7:6770 isn’t reachable from here and mac.local isn’t a name here. ' +
        'This machine is on 10.0.4.17, and isn’t on Tailscale. ' +
        'Run Tailscale on this machine, signed in to the workspace’s tailnet, or put it on the workspace’s network, then run the line Settings › Computers shows now.',
    )
  })

  it('says the way through that fits whether either is on Tailscale', () => {
    const lan = [{ address: '192.168.1.24:6770', result: 'no-answer' }] as const
    expect(unreachableWords(lan, { addresses: ['10.0.4.17'], tailscale: false })).toContain('Run Tailscale on both')
    expect(unreachableWords(lan, { addresses: ['10.0.4.17', '100.101.2.3'], tailscale: true })).toContain(
      'This machine is on 10.0.4.17, and on Tailscale. Run Tailscale on the workspace too',
    )
    expect(unreachableWords(tried, { addresses: ['100.101.2.3'], tailscale: true })).toContain(
      'This machine has no network address but Tailscale’s. Both are on Tailscale',
    )
    expect(unreachableWords(lan, { addresses: [], tailscale: false })).toContain('This machine has no network address.')
  })

  it('says the workspace’s computer is there where it refused, and each address that answered or couldn’t be tried', () => {
    const words = unreachableWords(
      [
        { address: '192.168.1.24:6770', result: 'refused' },
        { address: '192.168.1.25:6770', result: 'answered' },
        { address: 'nonsense', result: 'failed' },
      ],
      { addresses: ['192.168.1.30', '192.168.1.31', '192.168.1.32'], tailscale: false },
    )
    expect(words).toContain('192.168.1.24:6770 refused the connection, 192.168.1.25:6770 answered and nonsense couldn’t be tried.')
    expect(words).toContain('This machine is on 192.168.1.30 and 192.168.1.31,')
    expect(words).toContain('check Althar is running there')
  })
})

describe('the worker’s own connection, as far as its workspace taking it', () => {
  it('says how far a connection got: something else there, or its workspace refusing this worker', () => {
    const at = (code: string, stage: 'tcp' | 'tls' | 'h2') => resultOf(Object.assign(new Error(code), { code, stage }))
    expect(at('ECONNREFUSED', 'tcp')).toBe('refused')
    expect(at('UNABLE_TO_VERIFY_LEAF_SIGNATURE', 'tls')).toBe('not-home')
    expect(at('ERR_TLS_CERT_ALTNAME_INVALID', 'tls')).toBe('not-home')
    expect(at('ETIMEDOUT', 'tls')).toBe('not-home')
    expect(at('ERR_SSL_SSLV3_ALERT_BAD_CERTIFICATE', 'tls')).toBe('rejected')
    expect(at('ERR_SSL_TLSV13_ALERT_CERTIFICATE_REQUIRED', 'h2')).toBe('rejected')
    expect(at('ECONNRESET', 'h2')).toBe('rejected')
  })

  it('answers only where its workspace takes it, over real connections on this computer', async () => {
    const root = realpathSync(mkdtempSync(join(tmpdir(), 'althar-reach-')))
    onTestFinished(() => removeTreeSync(root))
    const file = workerCertificates(root, true)
    const read = (name: string) => readFileSync(file(name), 'utf8')
    const identity = { ca: read('home-ca.pem'), cert: read('enrolled.pem'), key: read('enrolled.key'), serverName: 'localhost' }
    const listening = async (server: Server | Http2SecureServer) => {
      await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve))
      onTestFinished(() => void server.close())
      return `localhost:${(server.address() as AddressInfo).port}`
    }
    // Its home: TLS by its authority, taking only workers it signed, then HTTP/2's first settings.
    const home = await listening(
      createSecureServer({
        cert: read('home.pem'),
        key: read('home.key'),
        ca: read('home-ca.pem'),
        requestCert: true,
        rejectUnauthorized: true,
      }),
    )
    // Another computer at the same address on another network: a port open, saying nothing a worker's TLS takes.
    const silent = createServer((socket) => socket.on('error', () => undefined))
    const elsewhere = await listening(silent)
    // A server of another authority: not its workspace.
    const other = await listening(createSecureServer({ cert: read('relay.pem'), key: read('relay.key') }))
    // Its workspace's certificate, refusing workers it didn't sign: as a workspace that took this one out would.
    const refusing = await listening(
      createSecureServer({
        cert: read('home.pem'),
        key: read('home.key'),
        ca: read('other-ca.pem'),
        requestCert: true,
        rejectUnauthorized: true,
      }),
    )
    const tried = await reachWorkspace([home, elsewhere, other, refusing], { dial: workspaceDial(identity), timeout: 1_500 })
    expect(tried.map((one) => one.result)).toEqual(['answered', 'not-home', 'not-home', 'rejected'])
    expect(tried[3]?.detail).toMatch(/ALERT|ECONNRESET/u)
  })
})
