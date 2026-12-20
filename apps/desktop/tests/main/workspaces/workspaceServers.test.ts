// @vitest-environment node
import { MessageChannel } from 'node:worker_threads'

import { ApiError, ClientAuthority, emitterPort, type NewServer, serverProtocol, ToolsApi } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { RpcServer } from 'effect/rpc'

import {
  ADD,
  addThrough,
  addTo,
  askDialog,
  askText,
  workspaceSilent,
  workspaceSilentOn,
  ownSkillsIn,
  PRESSED_AGAIN,
  shownOf,
  variablesOf,
} from '../../../src/main/workspaces/servers'

/*
 * This computer's MCP servers, added to a workspace by main itself: a window is
 * told each one's name and the variables it reads, never what its settings
 * write out; the person is asked in the system's words; and main adds each
 * through a connection of its own, saying in the workspace's words what it didn't
 * take.
 */

const github: NewServer = {
  name: 'github',
  command: 'npx',
  args: ['-y', '@github/github-mcp-server'],
  env: { GITHUB_TOKEN: '${GITHUB_TOKEN}', MODE: 'written-out-secret' },
}
const docs: NewServer = { name: 'docs', url: 'https://docs.example.com/mcp', headers: { Authorization: 'Bearer {env:DOCS_TOKEN}' } }

/** A workspace taking servers over a port of a connection opened to it, refusing one whose name it has; or, `silent`, never answering. */
const workspace = (has: ReadonlyArray<string>, silent = false) =>
  Effect.gen(function* () {
    const added: Array<{ readonly server: NewServer; readonly agents: ReadonlyArray<string> }> = []
    const channel = new MessageChannel()
    const scope = yield* Effect.scope
    // Only AddServer is asked of it; the rest of the group isn't the workspace's to answer here.
    const refuse = () => Effect.fail(new ApiError({ reason: 'NotFound', message: 'Not in this test.' }))
    const handlers = Object.fromEntries([...ToolsApi.requests.keys()].map((tag) => [tag, refuse])) as never
    yield* Effect.forkIn(
      Layer.launch(
        RpcServer.layer(ToolsApi).pipe(
          Layer.provide(
            ToolsApi.toLayer({
              ...(handlers as object),
              AddServer: ({ server, agents }: { readonly server: NewServer; readonly agents: ReadonlyArray<string> }) =>
                silent
                  ? Effect.andThen(
                      Effect.sync(() => void added.push({ server, agents })),
                      Effect.never,
                    )
                  : has.includes(server.name)
                    ? Effect.fail(
                        new ApiError({ reason: 'ServerRefused', message: `Claude Code already has a server named ${server.name}.` }),
                      )
                    : Effect.sync(() => void added.push({ server, agents })),
            } as never),
          ),
          Layer.provide(Layer.succeed(ClientAuthority, (effect) => effect)),
          Layer.provide(serverProtocol(emitterPort(channel.port1))),
        ),
      ),
      scope,
    )
    yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
    return { port: channel.port2 as unknown as Electron.MessagePortMain, added }
  })

describe('this computer’s servers, added to a workspace by main', () => {
  it('tells a window each one’s name and the variables it reads, and nothing its settings write out', () => {
    assert.deepStrictEqual(variablesOf(github), ['GITHUB_TOKEN'])
    assert.deepStrictEqual(variablesOf(docs), ['DOCS_TOKEN'])
    assert.deepStrictEqual(variablesOf({ name: 'plain', command: 'x' }), [])
    // A variable in what it runs, or in its address, is one the workspace needs set too.
    assert.deepStrictEqual(variablesOf({ name: 'paid', command: 'npx', args: ['paid-mcp', '--api-key', '${PAID_KEY}'] }), ['PAID_KEY'])
    assert.deepStrictEqual(variablesOf({ name: 'maps', url: 'https://maps.example/mcp?key={env:MAPS_KEY}&team=${TEAM}' }), [
      'MAPS_KEY',
      'TEAM',
    ])
    const shown = shownOf([github, docs])
    assert.deepStrictEqual(shown, [
      { name: 'github', reads: ['GITHUB_TOKEN'] },
      { name: 'docs', reads: ['DOCS_TOKEN'] },
    ])
    assert.notInclude(JSON.stringify(shown), 'written-out-secret')
  })

  it('asks the person in plain words, saying what their settings write out goes too', () => {
    assert.deepStrictEqual(askText(['github'], 'studio'), {
      message: 'Add github to studio?',
      detail: 'It goes into studio’s agents’ settings as your agents keep it here, with any tokens written out in its settings.',
      add: 'Add',
      cancel: 'Cancel',
    })
    assert.strictEqual(askText(['github', 'docs'], 'studio').message, 'Add 2 MCP servers to studio?')
    // Cancel is the dialog's default, and what closing it says: only a press on Add sends them.
    const asked = askDialog(['github'], 'studio')
    assert.deepStrictEqual([asked.buttons[ADD], asked.buttons[asked.defaultId], asked.buttons[asked.cancelId]], ['Add', 'Cancel', 'Cancel'])
    assert.notStrictEqual(asked.defaultId, ADD)
  })

  it.live('adds each through its own connection to the workspace, and says in the workspace’s words what it didn’t take', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const there = yield* workspace(['docs'])
        const failed = yield* Effect.promise(() => addThrough(there.port, [github, docs], ['claude', 'codex']))
        assert.deepStrictEqual(failed, ['Claude Code already has a server named docs.'])
        assert.deepStrictEqual(there.added, [{ server: github, agents: ['claude', 'codex'] }])
      }),
    ),
  )

  it.live('gives up on a workspace that never answers, says the one it was at may have been added, and sends it nothing more', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const there = yield* workspace([], true)
        const failed = yield* Effect.promise(() => addThrough(there.port, [github, docs], ['claude'], new AbortController().signal, 50))
        assert.deepStrictEqual(failed, [workspaceSilentOn('github')])
        assert.include(failed[0], 'may have been added or not')
        assert.deepStrictEqual(
          there.added.map((one) => one.server.name),
          ['github'],
        )
      }),
    ),
  )

  it.live('gives up quietly where the person pressed Add again: the new press says what came of it', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const there = yield* workspace([], true)
        const first = new AbortController()
        const adding = addThrough(there.port, [github, docs], ['claude'], first.signal, 60_000)
        yield* Effect.promise(() => new Promise((resolve) => setTimeout(resolve, 20)))
        first.abort(PRESSED_AGAIN)
        assert.deepStrictEqual(yield* Effect.promise(() => adding), [])
        const never = () => new Promise<Electron.MessagePortMain>(() => {})
        const opening = new AbortController()
        const opened = addTo(never, [github], ['claude'], opening.signal, { open: 60_000, each: 60_000 })
        opening.abort(PRESSED_AGAIN)
        assert.deepStrictEqual(yield* Effect.promise(() => opened), [])
      }),
    ),
  )

  it('gives up on a connection to the workspace that never opens, within its limit or as its window goes', async () => {
    const never = () => new Promise<Electron.MessagePortMain>(() => {})
    assert.deepStrictEqual(await addTo(never, [github], ['claude'], new AbortController().signal, { open: 50, each: 50 }), [
      workspaceSilent(),
    ])
    const window = new AbortController()
    const asked = addTo(never, [github], ['claude'], window.signal, { open: 60_000, each: 60_000 })
    window.abort()
    assert.deepStrictEqual(await asked, [workspaceSilent()])
    // One that can't open says why, in its own words.
    const refused = () => Promise.reject(new Error('Reconnect to the workspace to open its preview.'))
    assert.deepStrictEqual(await addTo(refused, [github], ['claude'], new AbortController().signal), [
      'Reconnect to the workspace to open its preview.',
    ])
  })
})

describe('this computer’s skills, for a workspace’s window', () => {
  const skill = { name: 'pdf', repo: 'anthropics/skills', subpath: 'skills/pdf', sha: 'a'.repeat(40), treeHash: 'c'.repeat(64) }

  it('reach the window only as the runtime says them, and none where the list is anything else', () => {
    assert.deepStrictEqual(ownSkillsIn([skill]), [skill])
    assert.deepStrictEqual(ownSkillsIn([]), [])
    for (const malformed of [
      null,
      'pdf',
      { skills: [skill] },
      [{ ...skill, sha: 'main' }],
      [{ ...skill, treeHash: undefined }],
      [{ ...skill, repo: 'https://evil.example/x' }],
      [skill, { name: '<img src=x>' }],
    ])
      assert.isNull(ownSkillsIn(malformed))
  })
})
