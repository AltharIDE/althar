import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { expect, it } from 'vitest'

import { HostError } from '../../src/config/errors'
import { parseOptions } from '../../src/config/options'

/*
 * What the host makes of what it is asked, as vectors, which the Rust host's own reading runs too
 * (apps/runtime/crates/host/tests/options.rs). ALTHAR_WRITE_VECTORS=1 makes new ones; otherwise the ones written are held to
 * what this one does now.
 */
const VECTORS = join(import.meta.dirname, '../../../runtime/crates/host/tests/vectors/options.json')
const HOME = '/home/host-owner'

interface Asked {
  readonly args: ReadonlyArray<string>
  readonly env?: Readonly<Record<string, string>>
}

const id = (prefix: string, digit: string) => `${prefix}_${digit.repeat(32)}`
const TLS = ['--tls-certificate', '/trusted/home', '--tls-key', '/private/key']
const WORKERS = ['configure-workers', '--worker-ca', '/trusted/ca', ...TLS]
const NETWORK = ['configure-network', '--origin', 'https://home.example', ...TLS]
const OWNER = ['claim-owner', '--owner-key', 'A'.repeat(43)]
const STDIO = ['connect-stdio', '--home-id', id('home', '1'), '--client-api-version']

const COMMANDS = [
  'configure-network',
  'disable-network',
  'pair',
  'devices',
  'revoke-device',
  'claim-owner',
  'configure-workers',
  'disable-workers',
  'enroll-worker',
  'revoke-worker',
  'worker-run',
  'worker-project-run',
  'worker-cancel',
  'worker-result',
  'worker-log',
  'connect-stdio',
  'init',
  'serve',
  'status',
  'setup',
  'setup-status',
  'install-service',
  'configure-updates',
  'update',
  'update-status',
  'release-info',
  'verify-release',
  'package-release',
  'update-worker',
  'recover-update',
  'recover-locked',
  'prepare-update',
  'help',
  'version',
]
/** One of each option, with a value it takes somewhere. */
const OPTIONS: ReadonlyArray<ReadonlyArray<string>> = [
  ['--origin', 'https://home.example'],
  ['--listen-address', '0.0.0.0'],
  ['--listen-port', '7000'],
  ['--tls-certificate', '/trusted/home'],
  ['--tls-key', '/private/key'],
  ['--approval-keys', 'keys.json'],
  ['--relay', 'relay.json'],
  ['--device-id', id('dev', 'c')],
  ['--owner-key', 'A'.repeat(43)],
  ['--owner-name', ' Mara’s laptop '],
  ['--worker-ca', '/trusted/ca'],
  ['--worker-relay', 'link.json'],
  ['--worker-certificate', 'worker.pem'],
  ['--worker-id', id('wrk', 'a')],
  ['--project-id', id('proj', '2')],
  ['--command-name', 'git-check'],
  ['--attempt-id', id('wpr', '3')],
  ['--offset', '12'],
  ['--after', id('dev', 'd')],
  ['--home-id', id('home', '1')],
  ['--client-api-version', '9'],
  ['--profile', './my profile/../other'],
  ['--worktrees', '/trees/'],
  ['--key-file', 'keys/master'],
  ['--project', './source one'],
  ['--service-name', 'personal-home'],
  ['--encrypted-credential', 'host.cred'],
  ['--installation', 'program'],
  ['--release-key', 'a.pub'],
  ['--manifest', 'm.json'],
  ['--update-feed', 'https://feed.example/latest.json'],
  ['--release-base-url', 'https://feed.example'],
  ['--release-sequence', '4'],
  ['--output', 'built'],
  ['--controller-pid', '12'],
  ['--json'],
  ['--wait'],
  ['--start'],
  ['--automatic-updates'],
  ['--manual-updates'],
  ['--apply'],
  ['--allow-incompatible'],
  ['--resume'],
  ['--run-setup'],
  ['--help'],
  ['-h'],
  ['--version'],
  ['--bogus'],
]
/** What each command needs, so an option beside it is what is judged. */
const WHOLE: ReadonlyArray<ReadonlyArray<string>> = [
  NETWORK,
  WORKERS,
  [...OWNER, '--owner-name', 'Laptop'],
  [...STDIO, '3'],
  ['revoke-device', '--device-id', id('dev', 'e')],
  ['enroll-worker', '--worker-certificate', '/w.pem'],
  ['revoke-worker', '--worker-id', id('wrk', 'b')],
  ['worker-run', '--worker-id', id('wrk', 'b')],
  ['worker-project-run', '--worker-id', id('wrk', 'b'), '--project-id', id('proj', '4'), '--command-name', 'x'],
  ['worker-cancel', '--attempt-id', id('wpr', '5')],
  ['worker-result', '--attempt-id', id('watt', '5')],
  ['worker-log', '--attempt-id', id('watt', '5')],
  ['setup', '--resume'],
  ['setup', '--manifest', '/m.json', '--release-key', '/a.pub'],
]
const NUMBERS = [
  '0',
  '1',
  '65535',
  '65536',
  '-1',
  '1.5',
  '1e3',
  '0x10',
  '0o17',
  '0b11',
  '010',
  ' 7 ',
  '+5',
  '.5',
  '5.',
  'abc',
  'Infinity',
  'NaN',
  '1_0',
  '9007199254740991',
  '9007199254740992',
  '0x',
  '1e',
  '٣',
]

const ASKED: ReadonlyArray<Asked> = [
  { args: [] },
  ...COMMANDS.map((command) => ({ args: [command] })),
  ...COMMANDS.flatMap((command) => OPTIONS.map((option) => ({ args: [command, ...option] }))),
  ...WHOLE.flatMap((whole) => OPTIONS.map((option) => ({ args: [...whole, ...option] }))),
  ...NUMBERS.flatMap((number) => [
    { args: [...NETWORK, '--listen-port', number] },
    { args: [...WORKERS, '--listen-port', number] },
    { args: [...STDIO, number] },
    { args: ['worker-log', '--attempt-id', id('watt', '5'), '--offset', number] },
    { args: ['package-release', '--release-sequence', number] },
    { args: ['recover-locked', '--controller-pid', number] },
  ]),
  ...['x', 'a b', '', '-a', '_a', 'A-_9', 'a'.repeat(60), 'a'.repeat(61), 'é'].map((name) => ({
    args: ['install-service', '--service-name', name],
  })),
  ...['', '  ', 'x\ny', '\u{1f600}'.repeat(60), '\u{1f600}'.repeat(61), 'x'.repeat(121), '\u{a0}Ada\u{feff}'].map((name) => ({
    args: [...OWNER, '--owner-name', name],
  })),
  { args: ['serve', 'status'] },
  { args: ['setup', 'status'] },
  { args: ['setup', 'status', '--json'] },
  { args: ['setup', '--json', 'status'] },
  { args: ['serve', '--profile'] },
  { args: ['serve', '--profile', '--json'] },
  { args: ['serve', '--profile', 'x\u{7f}y'] },
  { args: ['serve', '--profile', 'a', '--profile', 'b'] },
  { args: ['status', '--json', '--json'] },
  { args: ['init', '--project', 'a', '--project', '/b/../c', '--project', '/'] },
  { args: ['setup', '--manifest', 'm.json', '--release-key', 'a.pub', '--run-setup'] },
  { args: ['setup', '--resume', '--run-setup', '--manifest', 'm.json', '--release-key', 'a.pub'] },
  { args: ['configure-updates', '--release-key', '/one', '--release-key', '/two', '--automatic-updates', '--manual-updates'] },
  { args: ['update', '--apply', '--allow-incompatible', '--wait'] },
  { args: ['help', '--wat'] },
  { args: ['--help', 'serve'] },
  { args: ['serve', '--help'] },
  ...['serve', 'init', 'status'].flatMap((command) =>
    [
      { XDG_CONFIG_HOME: '/config' },
      { XDG_CONFIG_HOME: '' },
      { XDG_CONFIG_HOME: 'relative' },
      { XDG_DATA_HOME: '/data/./x/' },
      { XDG_DATA_HOME: 'x\ny' },
      { ALTHAR_HOST_PROFILE: '/host-data' },
      { ALTHAR_HOST_PROFILE: '' },
      { CREDENTIALS_DIRECTORY: '/run/credentials/host' },
      { CREDENTIALS_DIRECTORY: 'relative' },
      { CREDENTIALS_DIRECTORY: '' },
    ].map((env) => ({ args: [command], env: env as Readonly<Record<string, string>> })),
  ),
  { args: ['serve', '--key-file', '/mine'], env: { CREDENTIALS_DIRECTORY: '/run/credentials/host' } },
  { args: ['serve', '--profile', '/mine'], env: { ALTHAR_HOST_PROFILE: '/other' } },
]

const made = ({ args, env = {} }: Asked) => {
  try {
    const options = JSON.stringify(parseOptions(args, env, HOME)).replaceAll(process.cwd(), '<cwd>')
    return { options: JSON.parse(options) as unknown }
  } catch (error) {
    if (!(error instanceof HostError) || error.code !== 'InvalidConfig') throw error
    return { refused: error.message }
  }
}

it.skipIf(process.platform === 'win32')('makes of what it is asked what the vectors say', () => {
  const now = ASKED.map((asked) => ({ ...asked, ...made(asked) }))
  if (process.env.ALTHAR_WRITE_VECTORS === '1') writeFileSync(VECTORS, `[\n${now.map((one) => JSON.stringify(one)).join(',\n')}\n]\n`)
  expect(now).toEqual(JSON.parse(readFileSync(VECTORS, 'utf8')))
})
