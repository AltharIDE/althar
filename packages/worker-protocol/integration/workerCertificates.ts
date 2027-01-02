import { execFileSync } from 'node:child_process'
import { chmodSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { budget } from '@althar/testing/budget'

export const workerCertificates = (root: string, extra = false) => {
  const path = (name: string): string => join(root, name)
  const openssl = (...args: string[]): void => {
    execFileSync('openssl', args, { cwd: root, timeout: budget.medium, stdio: 'pipe' })
  }
  // Its extensions from a file of its own, not `-addext`: beside those of the system's own settings, as a Mac's openssl adds
  // them, a certificate would say twice whether it is an authority, and be none.
  const authority = (name: string): void => {
    writeFileSync(
      path(`${name}.cnf`),
      '[req]\ndistinguished_name=name\nx509_extensions=authority\n[name]\n[authority]\nbasicConstraints=critical,CA:true\nkeyUsage=critical,keyCertSign\nsubjectKeyIdentifier=hash\n',
    )
    openssl(
      'req',
      '-new',
      '-x509',
      '-newkey',
      'ec',
      '-pkeyopt',
      'ec_paramgen_curve:P-256',
      '-nodes',
      '-days',
      '1',
      '-subj',
      `/CN=${name}`,
      '-keyout',
      `${name}.key`,
      '-out',
      `${name}.pem`,
      '-config',
      `${name}.cnf`,
    )
  }
  const issue = (name: string, use: 'serverAuth' | 'clientAuth', issuer = 'home-ca'): void => {
    const san = use === 'serverAuth' ? '\nsubjectAltName=DNS:localhost' : ''
    writeFileSync(
      path(`${name}.ext`),
      `basicConstraints=critical,CA:false\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=${use}${san}\n`,
    )
    openssl(
      'req',
      '-new',
      '-newkey',
      'ec',
      '-pkeyopt',
      'ec_paramgen_curve:P-256',
      '-nodes',
      '-subj',
      `/CN=${name}`,
      '-keyout',
      `${name}.key`,
      '-out',
      `${name}.csr`,
    )
    openssl(
      'x509',
      '-req',
      '-in',
      `${name}.csr`,
      '-CA',
      `${issuer}.pem`,
      '-CAkey',
      `${issuer}.key`,
      '-CAcreateserial',
      '-extfile',
      `${name}.ext`,
      '-days',
      '1',
      '-out',
      `${name}.pem`,
    )
  }
  authority('home-ca')
  if (extra) authority('other-ca')
  issue('home', 'serverAuth')
  issue('enrolled', 'clientAuth')
  if (extra) {
    issue('unenrolled', 'clientAuth')
    issue('relay', 'serverAuth', 'other-ca')
  }
  for (const name of ['home-ca', 'home', 'enrolled', ...(extra ? ['other-ca', 'unenrolled', 'relay'] : [])])
    chmodSync(path(`${name}.pem`), 0o600)
  return path
}
