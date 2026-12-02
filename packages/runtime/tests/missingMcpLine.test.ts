import { assert, it } from '@effect/vitest'
import { missingMcpLine } from '../src/words'

it('says one missing server by its name, several listed, in the worker’s own name', () => {
  assert.deepStrictEqual(missingMcpLine('hermes-box', ['playwright']), {
    about: 'mcp-missing:hermes-box:playwright',
    title: 'playwright isn’t on hermes-box.',
    description: null,
  })
  const many = missingMcpLine('hermes-box', ['playwright', 'site-browser', 'node_repl'])
  assert.strictEqual(many.title, '3 of its MCP servers aren’t on hermes-box.')
  assert.strictEqual(many.description, 'playwright, site-browser, node_repl')
})

it('keys the line by worker and set, whatever the order, so it is said again only when either changes', () => {
  const key = (worker: string, names: string[]) => missingMcpLine(worker, names).about
  assert.strictEqual(key('a', ['x', 'y']), key('a', ['y', 'x']))
  assert.notStrictEqual(key('a', ['x', 'y']), key('a', ['x']))
  assert.notStrictEqual(key('a', ['x']), key('b', ['x']))
})
