import { mkdtempSync, readFileSync, realpathSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { keeperOf } from '@althar/provider-adapters'
import { vectors } from '@althar/testing/vectors'
import { describe, it } from 'vitest'

import { laidOut, type Tree, treeOf } from '../../../../provider-adapters/tests/vectors/stagedTree'
import { editInPlace } from '../../../src/agents/tools/mcpSync'

/*
 * An agent's file edited in place (OpenCode's `opencode.json`), for the Rust to leave the same bytes with the same modes
 * (apps/runtime/crates/agents/tests/agents/vectors/in_place.rs): a server added, set over, and taken out, in files laid out
 * every way a person might, their comments, unknown fields and line ends among them; and a file that isn't JSON, or isn't
 * text, left as it is.
 */

const FILE = new URL('../../../../../apps/runtime/crates/agents/tests/vectors/inPlace.json', import.meta.url)

const FILES: ReadonlyArray<string> = [
  '{}',
  '{}\n',
  ' {\n}\n',
  '{\n  "$schema": "https://opencode.ai/config.json"\n}\n',
  '{"mcp":{}}',
  '{ "mcp": { } }\n',
  '{"mcp":{"a":{"command":["a"]}},"theme":"x"}',
  '{"mcp":{"a":1,"b":2,"c":[3,{"d":4}]}}\n',
  '{\n  // mine\n  "mcp": {\n    // the first\n    "a": { "type": "local", "command": ["a"] }, // after it\n    /* the second */\n    "b": {\n      "url": "https://b.example", // where\n    },\n  },\n  "theme": "x", /* last */\n}\n',
  '{\n\t"theme": "x",\n\t"mcp": {\n\t\t"b": {},\n\t\t"a": {}\n\t}\n}\n',
  '{\r\n    "mcp": {\r\n        "a": true\r\n    },\r\n    "z": 1\r\n}\r\n',
  '{\r"mcp": {\r"b": 1}}',
  '// first\n\n{ "mcp" : { "a" : { } , "a" : 2 } } // last',
  '{"theme": "é𝒳", "mcp": {"é": "\\u00e9"}, "mcp": {"a": 1}}',
  '{"mcp": {"a": 1 /* on\n two lines */, "b": 2}}',
  '{"mcp": {"a": 1 // here\n}}',
  '{"mcp":\n{\n"a":\n1\n,\n"b":\n2\n}\n}',
  '{\n  "mcp": {\n\n    "a": 1,\n\n    "b": 2\n\n  }\n}',
  '{\n  "mcp": { "a": [ 1, 2 ], /* it\'s "here" */ "b": -1.5e3 }, "x": [\n1 ]}',
  '/* a note\n   { "mcp": 0.5 1.x "\\q \\u12 } */ { "mcp": { "a": 1 } }',
  '{\n    "deep": { "er": 1 },\n    "mcp": {\n        "b": { "command": ["b"],\n               "environment": { "K": "v" } }\n    }\n}',
  '{"mcp":{"a":1,},}',
  '{\n  "mcp": {\n    "a": { "b": [1,], }, // theirs\n  },\n}\n',
  '{"mcp":{"a":1 /* one */ ,\n// two\n}}',
  '[]',
  'null',
  '"mcp"',
  '{"mcp":null}',
  '{"mcp":[1]}',
  '{"mcp":"a"}',
  '{"mcp":1}',
  '{"mcp":false}',
]
const VALUES: Readonly<Record<string, Record<string, unknown> | undefined>> = {
  'a server': { type: 'local', command: ['npx', '-y', 'x "y"'], environment: { K: '{env:K}', '1': 'é\u2028' } },
  'an empty one': {},
  'nothing, taken out': undefined,
}
const NAMES = ['a', 'b', 'é', 'my "own"']

const PLACES: Readonly<Record<string, Tree>> = {
  'where there is none': {},
  'where its folder is there': { 'config/opencode': { folder: true, mode: '700' } },
  'one only the person may read': { 'config/opencode/opencode.json': { text: '{"mcp":{"a":1}}\n', mode: '600' } },
  'one with an odd mode': { 'config/opencode/opencode.json': { text: '{"mcp":{"a":1}}\n', mode: '755' } },
  'a link to it': {
    'config/opencode/opencode.json': { link: '../../kept/there.json' },
    'kept/there.json': { text: '{"mcp":{"a":1}}\n', mode: '640' },
  },
  'a link to a link to it': {
    'config/opencode/opencode.json': { link: '<root>/kept/one.json' },
    'kept/one.json': { link: 'two.json' },
    'kept/two.json': '{"mcp":{"a":1}}\n',
  },
  'a link to nothing yet': { 'config/opencode/opencode.json': { link: '<root>/kept/new.json' }, 'kept/other.json': '{}' },
  'its folder a link': {
    'config/opencode': { link: '<root>/kept' },
    'kept/opencode.json': '{"mcp":{"a":1}}\n',
  },
  'a folder in its place': { 'config/opencode/opencode.json': { folder: true } },
  'a file for its folder': { 'config/opencode': 'a file' },
  'a file with nothing in it': { 'config/opencode/opencode.json': '' },
  'one cut short': { 'config/opencode/opencode.json': '{"mcp":{"a":1}' },
  'two values': { 'config/opencode/opencode.json': '{} {}' },
  'a comment between two digits': { 'config/opencode/opencode.json': '{"a":1/**/2}' },
  'a comma alone': { 'config/opencode/opencode.json': '{,}' },
  'a merge half done': { 'config/opencode/opencode.json': '{\n<<<<<<< ours\n"mcp":{}\n}' },
  'bytes that are no text': { 'config/opencode/opencode.json': { bytes: '//8=' } },
}

describe('an agent’s file edited in place, for the Rust', () => {
  it.skipIf(process.platform === 'win32')('is left the same, byte for byte', () => {
    const { keeps } = keeperOf('opencode')
    if (keeps.kind !== 'file') throw new Error('OpenCode’s file is edited in place.')
    const { vector, kept } = vectors(FILE)
    const was = process.umask(0o022)
    try {
      const left = (tree: Tree, name: string, value: Record<string, unknown> | undefined, read: (root: string) => unknown) => {
        const root = realpathSync(mkdtempSync(join(tmpdir(), 'althar-in-place-')))
        try {
          laidOut(root, tree)
          try {
            editInPlace(join(root, 'config/opencode/opencode.json'), keeps, name, value)
          } catch (error) {
            const { code, message } = error as NodeJS.ErrnoException
            const system = code !== undefined || message.endsWith('isn’t a file.')
            return { refused: system ? 'the system' : message.replaceAll(root, '<root>'), left: read(root) }
          }
          return { left: read(root) }
        } finally {
          rmSync(root, { recursive: true, force: true })
        }
      }
      for (const text of FILES)
        for (const name of NAMES)
          for (const [said, value] of Object.entries(VALUES)) {
            const tree = { 'config/opencode/opencode.json': text }
            const read = (root: string) => readFileSync(join(root, 'config/opencode/opencode.json'), 'utf8')
            vector(`${JSON.stringify(text)}, ${name}, ${said}`, { text, name, value: value ?? null }, left(tree, name, value, read))
          }
      for (const [said, tree] of Object.entries(PLACES))
        for (const [what, value] of Object.entries(VALUES))
          vector(`${said}, ${what}`, { tree, name: 'a', value: value ?? null }, left(tree, 'a', value, treeOf))
      kept()
    } finally {
      process.umask(was)
    }
  })
})
