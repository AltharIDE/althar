import { createPrivateKey, X509Certificate } from 'node:crypto'
import { once } from 'node:events'
import type { AddressInfo } from 'node:net'
import { connect, createServer } from 'node:tls'

import { describe, expect, it } from 'vitest'

import { tlsPublicKeyPin } from '../../src/https/https'
import {
  authoritySignedCertificate,
  issueCertificate,
  newAuthority,
  newKey,
  SERVER_CERTIFICATE_DAYS,
  selfSignedCertificate,
} from '../../src/https/selfSigned'

const DAY = 24 * 60 * 60_000

describe('a workspace’s self-signed certificate', () => {
  it('is a P-256 certificate signed by its own key, for the names given, into 2049', () => {
    const now = Date.now()
    const made = selfSignedCertificate('Althar on Studio Mac', ['studio-mac.local', 'localhost'], now)
    const certificate = new X509Certificate(made.certificate)
    expect(certificate.publicKey.asymmetricKeyDetails?.namedCurve).toBe('prime256v1')
    expect(certificate.verify(certificate.publicKey)).toBe(true)
    expect(certificate.checkPrivateKey(createPrivateKey(made.key))).toBe(true)
    expect(certificate.subjectAltName).toBe('DNS:studio-mac.local, DNS:localhost')
    expect(certificate.subject).toBe('CN=Althar on Studio Mac')
    expect(Date.parse(certificate.validFrom)).toBeLessThan(now)
    // As long as a .local home's always has, which clients released before its authority trust by its bytes.
    expect(Date.parse(certificate.validTo) - now).toBeGreaterThan(825 * DAY)
    expect(certificate.raw.length).toBeLessThan(600)
  })

  it('names an IP address as one, which a client matches by its bytes', () => {
    const made = new X509Certificate(
      selfSignedCertificate('Althar', ['100.64.0.7', 'fd7a:115c:a1e0::1', '::ffff:10.0.0.1'], Date.now()).certificate,
    )
    expect(made.subjectAltName).toBe('IP Address:100.64.0.7, IP Address:FD7A:115C:A1E0:0:0:0:0:1, IP Address:0:0:0:0:0:FFFF:A00:1')
    expect(made.checkIP('100.64.0.7')).toBe('100.64.0.7')
    expect(made.checkIP('fd7a:115c:a1e0::1')).toBe('fd7a:115c:a1e0::1')
  })

  it('names an unnamed workspace Althar, and cuts a long name to what a common name holds', () => {
    expect(new X509Certificate(selfSignedCertificate('', ['mac.local'], Date.now()).certificate).subject).toBe('CN=Althar')
    const long = new X509Certificate(selfSignedCertificate('A'.repeat(90), ['mac.local'], Date.now()).certificate)
    expect(long.subject).toBe(`CN=${'A'.repeat(64)}`)
  })

  it('keeps its key, and so the pin a paired phone holds, when made again', () => {
    const first = selfSignedCertificate('Althar', ['mac.local'], Date.now())
    const again = selfSignedCertificate('Althar', ['renamed-mac.local'], Date.now(), first.key)
    expect(again.key).toBe(first.key)
    expect(tlsPublicKeyPin(again.certificate)).toBe(tlsPublicKeyPin(first.certificate))
  })

  it('serves TLS that a client trusting only it accepts, for its name', async () => {
    const made = selfSignedCertificate('Althar', ['localhost'], Date.now())
    const server = createServer({ cert: made.certificate, key: made.key }, (socket) => socket.end('ok'))
    server.listen(0, '127.0.0.1')
    await once(server, 'listening')
    try {
      const { port } = server.address() as AddressInfo
      const socket = connect({ host: '127.0.0.1', port, servername: 'localhost', ca: made.certificate })
      const [data] = (await once(socket, 'data')) as [Buffer]
      expect(socket.authorized).toBe(true)
      expect(data.toString()).toBe('ok')
      socket.destroy()
    } finally {
      server.close()
    }
  })
})

describe('a workspace’s own certificate authority', () => {
  const now = Date.now()
  const authority = newKey()
  const ca = issueCertificate({
    name: 'Althar workspace workers',
    publicKey: authority.publicKey,
    use: { kind: 'authority' },
    selfKey: authority.key,
    now,
  })
  const issuer = { certificate: ca, key: authority.key }

  it('is an authority that signs, and signs a server and a client it names', () => {
    const made = new X509Certificate(ca)
    expect(made.ca).toBe(true)
    expect(made.verify(made.publicKey)).toBe(true)
    expect(made.keyUsage).toBeUndefined()
    const worker = newKey()
    const client = new X509Certificate(
      issueCertificate({ name: 'wrk_0123', publicKey: worker.publicKey, use: { kind: 'client' }, issuer, now }),
    )
    expect(client.ca).toBe(false)
    expect(client.subject).toBe('CN=wrk_0123')
    expect(client.issuer).toBe('CN=Althar workspace workers')
    expect(client.checkIssued(made)).toBe(true)
    expect(client.verify(made.publicKey)).toBe(true)
    expect(client.keyUsage).toEqual(['1.3.6.1.5.5.7.3.2'])
  })

  it('makes a mutual TLS handshake that trusts only it, for the name the server carries', async () => {
    const server = newKey()
    const serving = issueCertificate({
      name: 'home',
      publicKey: server.publicKey,
      use: { kind: 'server', hosts: ['home.althar.invalid'] },
      issuer,
      now,
    })
    const worker = newKey()
    const client = issueCertificate({ name: 'wrk', publicKey: worker.publicKey, use: { kind: 'client' }, issuer, now })
    const tls = createServer({ cert: serving, key: server.key, ca, requestCert: true, rejectUnauthorized: true }, (socket) =>
      socket.end(socket.authorized ? 'ok' : 'no'),
    )
    tls.listen(0, '127.0.0.1')
    await once(tls, 'listening')
    try {
      const { port } = tls.address() as AddressInfo
      const socket = connect({ host: '127.0.0.1', port, servername: 'home.althar.invalid', ca, cert: client, key: worker.key })
      const [data] = (await once(socket, 'data')) as [Buffer]
      expect(socket.authorized).toBe(true)
      expect(data.toString()).toBe('ok')
      socket.destroy()
    } finally {
      tls.close()
    }
  })

  it('is made whole by newAuthority: CA:TRUE, signing certificates, for clients as for workers', () => {
    const made = newAuthority('Althar workspace clients', now)
    const certificate = new X509Certificate(made.certificate)
    expect(certificate.ca).toBe(true)
    expect(certificate.subject).toBe('CN=Althar workspace clients')
    expect(certificate.verify(certificate.publicKey)).toBe(true)
    expect(certificate.checkPrivateKey(createPrivateKey(made.key))).toBe(true)
    expect(certificate.publicKey.asymmetricKeyDetails?.namedCurve).toBe('prime256v1')
    // Critical basic constraints, CA:TRUE, and a critical key usage of keyCertSign and cRLSign, as OpenSSL and iOS ask of
    // an anchor that signs, by their DER.
    expect(certificate.raw.includes(Buffer.from('0603551d130101ff040830060101ff020100', 'hex'))).toBe(true)
    expect(certificate.raw.includes(Buffer.from('0603551d0f0101ff040403020106', 'hex'))).toBe(true)
  })

  it('signs a home’s server certificate as iOS asks of one at a name that isn’t .local, lasting 397 days', () => {
    // support.apple.com/103769: a key of 256 bits or more for EC, a SHA-2 signature, the server's name in its subject
    // alternative names, the serverAuth extended key usage, and 825 days or fewer from its start to its end.
    const made = newAuthority('Althar workspace clients', now)
    const served = authoritySignedCertificate('Althar on fedora', ['fedora.home.arpa', 'localhost'], now, made)
    const certificate = new X509Certificate(served.certificate)
    const authority = new X509Certificate(made.certificate)
    expect(certificate.publicKey.asymmetricKeyDetails?.namedCurve).toBe('prime256v1')
    expect(certificate.subjectAltName).toBe('DNS:fedora.home.arpa, DNS:localhost')
    expect(certificate.checkHost('fedora.home.arpa')).toBe('fedora.home.arpa')
    expect(certificate.keyUsage).toEqual(['1.3.6.1.5.5.7.3.1'])
    expect(certificate.ca).toBe(false)
    expect(certificate.checkIssued(authority)).toBe(true)
    expect(certificate.verify(authority.publicKey)).toBe(true)
    expect(certificate.checkPrivateKey(createPrivateKey(served.key))).toBe(true)
    expect(Date.parse(certificate.validFrom)).toBeLessThan(now)
    expect(Date.parse(certificate.validTo) - Date.parse(certificate.validFrom)).toBe(SERVER_CERTIFICATE_DAYS * DAY)
    // ecdsa-with-SHA256, as the certificate's signature algorithm, after its signed part.
    expect(certificate.raw.includes(Buffer.from('06082a8648ce3d040302', 'hex'))).toBe(true)
    // Made again from the same key: the pin a paired phone holds stays.
    const again = authoritySignedCertificate('Althar on fedora', ['fedora.home.arpa'], now, made, served.key)
    expect(again.key).toBe(served.key)
    expect(tlsPublicKeyPin(again.certificate)).toBe(tlsPublicKeyPin(served.certificate))
    expect(again.certificate).not.toBe(served.certificate)
  })

  it('needs a key to sign with', () => {
    expect(() => issueCertificate({ name: 'x', publicKey: newKey().publicKey, use: { kind: 'client' }, now })).toThrow()
  })
})
