import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { vectors } from '@althar/testing/vectors'

import { inkFor, mcpNameOf, plainTitle } from '@althar/contracts'
import { taskOfChange, threadOfChange } from '../../../packages/persistence-sqlite/src/writes/changeOf'
import { words } from '../../../packages/words/src'
import { backgroundOf, headlineOf, reasonOf } from '../../../packages/runtime/src/policy/permissions/questions'
import { shortCommand } from '../../../packages/runtime/src/policy/rules/shellCommands'
import { freeSlug, roleFor, slugify } from '../../../packages/runtime/src/workspace/projects/projects'

/*
 * What the TypeScript answers where the Rust runtime works the same thing out itself, kept beside the crate that does and
 * held here to what it answers now (`ALTHAR_WRITE_VECTORS=1` writes them).
 */

const crates = join(import.meta.dirname, '../crates')

/** Parts of lines, put together every way: what may come first, what runs, and what follows. */
const FIRST = ['', 'cd /a/b && ', 'cd "x y"; pushd c && ', 'FOO=1 timeout -s KILL 30 ', '(', 'if ! ', 'sudo -u me env -i ', '# note\n']
const RUNS = [
  'bun run "my script"',
  './node_modules/.bin/vp dev --config=../../a.ts --port 3',
  'npx -y a --cwd ../x --mode=/y',
  "echo '>' it\\'s $'a\\'b' \"c\\\"d $e\"",
  'printf 1>out "2>" 2>&1 <in',
  'git commit -m "" --prefix https://a/b',
  'x$(y)',
]
const LAST = ['', ' | tail -20', ' 2>&1 | (grep x)', ' ) )', ' &> all.log & wait', ' ;; b || c |& d', '\nls #end']

describe('SQL both ask by', () => {
  it('names the thread and the task a change is of', () => {
    const kept = (name: string) => readFileSync(join(crates, `read/src/sql/${name}.sql`), 'utf8').trimEnd()
    assert.strictEqual(kept('threadOfChange'), threadOfChange.trimEnd())
    assert.strictEqual(kept('taskOfChange'), taskOfChange.trimEnd())
  })
})

describe('what Rust works out as the TypeScript does', () => {
  it('a line at a glance', () => {
    const { vector, kept } = vectors(join(crates, 'rules/tests/vectors/shortCommand.json'))
    const lines = new Set<string>()
    // Every line the TypeScript's own tests shorten, by what they write.
    const tests = join(import.meta.dirname, '../../../packages/runtime/tests/policy/rules')
    for (const file of readdirSync(tests).filter((name) => name.endsWith('.test.ts')))
      for (const [, written = ''] of readFileSync(join(tests, file), 'utf8').matchAll(
        /shortCommand\(('(?:[^'\\\n]|\\.)*'|"(?:[^"\\\n]|\\.)*")\)/g,
      ))
        lines.add(new Function(`return ${written}`)() as string)
    for (const first of FIRST) for (const runs of RUNS) for (const last of LAST) lines.add(`${first}${runs}${last}`)
    for (const line of [
      '\u00a0a\u2003b ',
      'a\u00a0b',
      'flatpak-spawn --host --env X ls',
      'env',
      '((a))',
      '( ( a ) )',
      '{ a; }',
      'a\\',
      "'open",
      '"open',
      "$'open",
    ])
      lines.add(line)
    for (const line of lines) vector(line, line, shortCommand(line))
    kept()
  })
  it('a tool’s name in plain words', () => {
    const own = vectors(join(crates, 'rules/src/toolNames.json'))
    for (const [tool, said] of Object.entries(words.errors.tool.althar)) own.vector(tool, null, said)
    own.kept()
    const { vector, kept } = vectors(join(crates, 'rules/tests/vectors/toolWords.json'))
    const names = ['propose_plan', 'create_pull_request_review', 'getIssueByID2', 'a.b-c', '__', '', 'x__y', 'a b', 'é_É', 'Ka']
    const servers = ['althar', 'ALTHAR', 'linear', 'my-server_2', 'sér', '']
    const titles = [
      'Run tests',
      ' mcp ',
      'mcp__',
      'mcp____a',
      'mcp_____a__b',
      'mcp.',
      'mcp.a',
      'althar',
      'althar.',
      'althar.\nx',
      'althar-propose_plan',
      'İ',
      'mcp__é__a',
    ]
    for (const server of servers)
      for (const name of names)
        titles.push(
          `mcp__${server}__${name}`,
          ` mcp.${server}.${name}\u00a0`,
          `${server}_${name}`,
          `${server}.${name}`,
          `${server}:${name}`,
          `${server}/${name}`,
        )
    for (const title of new Set(titles)) vector(title, title, { named: mcpNameOf(title) ?? null, plain: plainTitle(title) })
    kept()
  })

  it('why a question is asked, from what was said before it', () => {
    const { vector, kept } = vectors(join(crates, 'rules/tests/vectors/why.json'))
    const long = 'It could keep every answer it gives in one place and also a table for each kind of them, whichever you like best'
    const cases: ReadonlyArray<readonly [string | undefined, ReadonlyArray<string>]> = [
      [undefined, []],
      ['', []],
      ['I looked. Two would do.', []],
      ['Two would do.\n\nWhich one?', ['Which one?']],
      ['Two would do.\n \t\nWhich one\n\n', ['Which one']],
      ['Two would do.\n\nWhich one?\n\nOr none?', []],
      ['Never this.\n\nThis one:\n- `a`\n- **b**\n\nWhich one?', []],
      ['a\r\n\r\nb', []],
      ['a\u2028\u2028b\u00a0\n\u00a0\nc?', []],
      [`${long}. ${long}.`, []],
      [`${long}! ${long}; so there: it is`, []],
      [`${long}, ${long}`, []],
      ['x'.repeat(200), []],
      ['x'.repeat(201), []],
      [`${'x'.repeat(198)} ${'y'.repeat(30)}`, []],
      [`${'x'.repeat(199)} ${'y'.repeat(30)}`, []],
      [`One.  Two. ${'😀 '.repeat(99)}.`, []],
      [`One. ${'😀'.repeat(120)}`, []],
      [`A. ${'b'.repeat(196)}.`, []],
      [`A. ${'b'.repeat(197)}.`, []],
    ]
    for (const [said, asked] of cases) vector(said ?? 'nothing', { said: said ?? null, asked }, reasonOf(said, asked) ?? null)
    kept()
  })

  it('a question’s headline and its background', () => {
    const { vector, kept } = vectors(join(crates, 'rules/tests/vectors/questions.json'))
    const long =
      'It could keep every answer it gives in one place, or a table for each kind, and which is better depends on you, me; and more'
    const asked = [
      '',
      'Which database?',
      'Which database? Postgres has `jsonb`. SQLite is a file.',
      'See 1.2.3 for it',
      'One. Two',
      'One.Two three! Four',
      '# Title\n\nWhich **one**?\n- a\n- b\r* c\u2028> d\n\n  1. e\n   2) f\n    3) g',
      '- \n- - x',
      '\n\n- x',
      '#no',
      '####### seven',
      '###### six',
      '```ts\ncode\n``` after ```open',
      '`a` and `b\nc` `',
      '[a link](http://x (y) z) and [b][c] [d](e',
      '__a__ ~~b~~ ***c***',
      long,
      `${long}. And so on.`,
      `${long.replaceAll(' ', '_')}?`,
      `${'😀 '.repeat(60)}?`,
      `${'x'.repeat(107)}😀 y`,
      `${'a'.repeat(100)},;: ${'b'.repeat(30)}`,
      `${'a'.repeat(109)}?`,
      `${'a'.repeat(110)}?`,
      `a ${'b'.repeat(120)}`,
      ` ${'b'.repeat(120)}`,
      'It ends so… Then?',
      'Wait… what?',
      '\u0085- x',
      'a\ufeffb? c',
      '>quoted? yes',
      '> > twice',
      '1.no 2. yes',
    ]
    for (const text of asked) vector(text, text, { headline: headlineOf(text), background: backgroundOf(text) })
    kept()
  })

  it('what a project and its repositories are called and drawn in', () => {
    const { vector, kept } = vectors(join(crates, 'place/tests/vectors/projectNames.json'))
    const names = [
      '',
      ' -- ',
      'Northwind Ops',
      'meridian-web',
      'Crème Brûlée',
      'ﬁne ①  ½',
      'İstanbul ΑΣ',
      'app.API_server',
      '日本語',
      `${'a'.repeat(47)} b`,
      `${'long name '.repeat(9)}`,
      'infra',
      'the-docs-app',
      'my_lib',
      'webapp',
      'K8S helm',
      '🙂 ops',
    ]
    for (const name of names) {
      const slug = slugify(name, 'project')
      const taken = [slug, `${slug}-2`, `${slug}-4`]
      const ink = inkFor(name, [])
      const said = {
        slug,
        folder: slugify(name, ''),
        taken,
        free: freeSlug(slug, taken),
        role: roleFor(name),
        ink,
        inked: inkFor(name, [ink]),
      }
      vector(name === '' ? 'nothing' : name, name, said)
    }
    kept()
  })
})
