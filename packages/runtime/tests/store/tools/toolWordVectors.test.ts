import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from 'vitest'

import { pictureSize, pictureType } from '../../../src/kit/files/artifactFiles'
import { diagnosticIn, diagnosticOf } from '../../../src/store/artifacts/diagnostics'
import { Output } from '../../../src/store/artifacts/handed'
import { BROUGHT_TOOLS, broughtTool } from '../../../src/store/tools/broughtTools'
import { commandIn, essentials, stoppedIn } from '../../../src/store/tools/toolCalls'
import { placed } from '../../support/storeVectors'

/*
 * What a store keeps of a tool call's input, of what a failed command printed and of a command's output as it comes, for the
 * Rust that keeps it to keep the same (apps/runtime/crates/store/src: tools, artifacts). Long words are said as `placed` reads
 * them.
 */

const { vector, kept } = vectors(new URL('../../../../../apps/runtime/crates/store/tests/vectors/toolWords.json', import.meta.url))
// The paths of the cases are Unix's: on Windows node reads them another way.
if (process.platform !== 'win32') afterAll(kept)

const INPUTS: ReadonlyArray<unknown> = [
  null,
  'ls',
  ['ls'],
  {},
  { command: 'ls -la' },
  { cmd: 'ls' },
  { command: null, cmd: ['git', 'commit', '-m', "it's done", '', 'a=b', 'é', 'x@y:z,1.0/%+'] },
  { command: ['ls', 3], cmd: 'never' },
  { command: 7 },
  { command: [] },
  { command: '‹é×4000›' },
  { command: '‹é×4001›', cmd: '‹x×4001›' },
  {
    file_path: 'a',
    filePath: 'b',
    path: 'c',
    notebook_path: 'd',
    old_path: 'e',
    new_path: 'f',
    destination: 'g',
    source: 'h',
    target: 'i',
  },
  { path: 3, content: 'x', 1: 'one' },
  { host: '‹h×254›', dangerouslyDisableSandbox: false },
  { host: 3, dangerouslyDisableSandbox: 'yes' },
  { changes: [{ path: 'a', diff: 'x' }, 'b', { diff: 'x' }, null] },
  { changes: { 'b.md': { diff: 'x' }, 'a.md': 1 } },
  { changes: null },
  { changes: 'x' },
]

const PRINTED: ReadonlyArray<string> = [
  '',
  'x\n(stopped by Althar: force-push)',
  '(stopped by Althar: delete-branch) (stopped by Althar: default-branch)',
  '(stopped by Althar: other)',
  'mkdir: Operation Not Permitted',
  'touch: Read-only file system',
  'cat: /home/me/.ssh/id: Operation not permitted',
  'cat: /home/me/.sshd: Operation not permitted',
  'cat: /home/me/.aws: Operation not permitted',
  'cat: /home/me/xssh/a: Operation not permitted',
  'Permission denied',
]

const COMMANDS: ReadonlyArray<string> = [
  'cat x',
  'sudo cat x',
  'echo; head -1 x',
  'a && tail x',
  'a || less x',
  'bun test | tail -50',
  'find . | xargs grep x',
  '(rg x)',
  '`sed x`',
  'env',
  'env | sort',
  'env CI=1 bun test',
  'env > x',
  'printenv',
  'catalog x',
  'node .env.js',
  'echo "PRIVATE KEY"',
  'CAT x',
  'cat',
  'strings',
]

const FAILED: ReadonlyArray<{
  readonly command?: string
  readonly printed: string
  readonly error: string | null
  readonly exit: number | null
  readonly rawOutput?: unknown
}> = [
  { printed: '', error: null, exit: null },
  { printed: '', error: null, exit: 1 },
  { printed: 'one\ntwo', error: 'two', exit: 0 },
  { printed: 'same', error: 'same', exit: null },
  { printed: 'two', error: 'one two', exit: null, rawOutput: { stdout: 'never', exitCode: 3 } },
  {
    printed: '',
    error: null,
    exit: null,
    rawOutput: { stdout: 'out', stderr: 'err', output: 'out', error: 4, message: ' m ', exit_code: 2.5, other: 'x' },
  },
  { printed: '', error: null, exit: 4, rawOutput: { exitCode: null, exit_code: 2 } },
  { printed: '', error: null, exit: null, rawOutput: { exitCode: 'x', exit_code: 2 } },
  { printed: '', error: null, exit: null, rawOutput: ['x'] },
  { printed: '', error: null, exit: null, rawOutput: 'words' },
  { printed: '\u001b[1;31mred\u001b[0m \u001b[?25l', error: ' \n', exit: null },
  { printed: 'password=made-up-for-a-test', error: null, exit: null },
  { printed: '‹a×4000›', error: null, exit: null },
  { printed: '‹a×1500›‹é×1500›‹b×1500›', error: null, exit: null },
  { printed: '‹start ×4000›password=made-up-for-a-test ‹end ×20000›', error: null, exit: 9 },
  { printed: 'password="‹x×5000›"', error: null, exit: null },
]

/** A command's output, step by step: more of it, or the whole of it again. */
const OUTPUTS: Readonly<Record<string, ReadonlyArray<{ readonly add: string } | { readonly replace: string }>>> = {
  chunks: [{ add: 'a' }, { add: '' }, { add: 'b\n' }, { add: '‹line\n×399›' }, { add: 'last\n' }, { add: 'one more' }],
  whole: [
    { replace: '```\nx\n```' },
    { replace: '```console\nx```' },
    { replace: '```SH\nx\n```' },
    { replace: '```sh x\n```' },
    { replace: '```\n```' },
    { replace: '```' },
  ],
  'too long, by lines': [{ add: '‹0123456789abcde\n×16384›' }, { add: 'x' }, { add: '‹y×40›\n' }],
  'too long, a line without end': [{ add: '‹é×131072›' }, { add: 'ab' }, { add: 'c' }, { add: '\n' }, { add: 'next' }],
  'too long, ending in a line’s end': [{ add: '‹x×262144›\n' }, { replace: 'short' }],
}

const bytes = (...parts: ReadonlyArray<string | ReadonlyArray<number>>) =>
  Buffer.concat(parts.map((part) => (typeof part === 'string' ? Buffer.from(part, 'latin1') : Buffer.from(part)))).toString('base64')

const PICTURES: ReadonlyArray<string> = [
  '',
  bytes('\u0089PNG\r\n\u001a\n', [0, 0, 0, 13], 'IHDR', [0, 0, 1, 2], [0, 0, 0, 3]),
  bytes('\u0089PNG\r\n\u001a\n', [0, 0, 0, 13], 'IHDR', [0, 0, 1, 2], [0, 0, 0]),
  bytes('\u0089PNG\r\n\u001a\n', [0, 0, 0, 13], 'IHDR', [0, 0, 0, 0], [0, 0, 0, 3]),
  bytes('GIF87a', [5, 0, 6, 1]),
  bytes('GIF89a', [5, 0]),
  bytes([0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2, 0xff, 0xff, 0xc0, 0, 17, 8, 0, 9, 0, 7, 1, 1]),
  bytes([0xff, 0xd8, 0xff, 0xd0, 0xff, 0xc4, 0, 2, 0xff, 0xc2, 0, 17, 8, 0, 9, 0, 7, 1, 1]),
  bytes([0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
  bytes([0xff, 0xd8, 0xff]),
  bytes('RIFF', [0, 0, 0, 0], 'WEBPVP8 ', [0, 0, 0, 0, 0, 0, 0, 0, 0, 0], [0x10, 0x40, 0x20, 0]),
  bytes('RIFF', [0, 0, 0, 0], 'WEBPVP8L', [0, 0, 0, 0, 0x2f], [0x12, 0x34, 0x56, 0xf8]),
  bytes('RIFF', [0, 0, 0, 0], 'WEBPVP8X', [0, 0, 0, 0, 0, 0, 0, 0], [1, 2, 3, 4, 5, 6]),
  bytes('RIFF', [0, 0, 0, 0], 'WEBPALPH', [0, 0, 0, 0, 0, 0, 0, 0]),
  bytes('RIFF', [0, 0, 0, 0], 'WAVE'),
  bytes('<svg/>'),
]

describe('a tool call as the store keeps it', () => {
  it('keeps what it needs of its input', () => {
    vector(
      'inputs',
      INPUTS,
      INPUTS.map((given) => placed(given)).map((given) => ({ command: commandIn(given) ?? null, ...essentials(given) })),
    )
  })

  it('says what stopped a command', () => {
    const calls = [
      { sandboxed: true, failed: true },
      { sandboxed: true, failed: false },
      { sandboxed: false, failed: true },
    ]
    vector(
      'stopped',
      PRINTED,
      PRINTED.map((printed) => calls.map((call) => stoppedIn(printed, call) ?? null)),
    )
  })

  it('says what a failed command printed', () => {
    vector(
      'reads',
      COMMANDS,
      COMMANDS.map((command) => diagnosticOf({ command, printed: 'x', error: null, exit: null, rawOutput: null }) === undefined),
    )
    vector(
      'diagnostics',
      FAILED,
      FAILED.map((failed) => placed(failed)).map((failed) => diagnosticOf({ command: undefined, rawOutput: undefined, ...failed }) ?? null),
    )
    const as = [null, 'x', { text: '' }, { text: 'x' }, { text: 'x', truncated: true, redacted: 1 }, { text: 3 }]
    vector(
      'diagnostics kept',
      as,
      as.map((value) => diagnosticIn(value)),
    )
  })

  it('keeps output as it comes', () => {
    for (const [name, steps] of Object.entries(OUTPUTS)) {
      const output = new Output('item')
      const after = placed(steps).map((step) => {
        if ('add' in step) output.add(step.add)
        else output.replace(step.replace)
        const tail = output.tail()
        return [
          output.text.length,
          output.text.slice(0, 30),
          output.dropped,
          output.terminal,
          tail.text.length,
          tail.text.slice(0, 30),
          tail.dropped,
        ]
      })
      vector(`output: ${name}`, steps, after)
    }
  })

  it('knows a picture by its header', () => {
    vector(
      'pictures',
      PICTURES,
      PICTURES.map((picture) => {
        const read = Buffer.from(picture, 'base64')
        const type = pictureType(read)
        return type === null ? [null, null] : [type, pictureSize(read, type) ?? null]
      }),
    )
  })

  it('knows the tools whose conversations it brings in', () => {
    vector('brought', null, { all: BROUGHT_TOOLS, unknown: broughtTool('claude') ?? null })
  })
})
