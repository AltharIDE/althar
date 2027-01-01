import { execFileSync } from 'node:child_process'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'

import { type Act, both, builds, type Ended, FAKED, type Name, runs, told, windows } from './commandLine'
import { folder } from './folders'

/*
 * A task of `althar`'s own, with no app open, in Rust (crates/cli, `local`) held to apps/cli's: each on a folder and a profile
 * of its own, made alike, with the same fake agents, given the same lines at the same points.
 */

builds()

/** A repository with one commit, and the arguments of a task on it. */
const given = (at: string, ...more: ReadonlyArray<string>) => {
  const repository = join(at, 'meridian')
  execFileSync('git', ['init', '--quiet', '-b', 'main', repository])
  const author = ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test']
  const at2026 = { GIT_AUTHOR_DATE: '2026-01-02T03:04:05Z', GIT_COMMITTER_DATE: '2026-01-02T03:04:05Z' }
  execFileSync('git', ['-C', repository, ...author, 'commit', '--allow-empty', '-qm', 'Start'], { env: { ...process.env, ...at2026 } })
  const places = ['--profile', join(at, 'profile'), '--worktrees', join(at, 'worktrees')]
  return [repository, '--task', 'Say hello', ...places, ...more]
}

/** What each wrote, its folder named alike, and the time of day. */
const session = async (acts: ReadonlyArray<Act>, ...more: ReadonlyArray<string>) => {
  const one = async (name: Name) => {
    const at = folder('cli-task')
    const ended = await runs(name, given(at, ...more), acts, FAKED)
    const named = (text: string) =>
      text
        .replaceAll(at, '<at>')
        .replaceAll('\\', '/')
        .replaceAll(/\b\d\d:\d\d\b/g, '<time>')
    const { code, out, err } = told(ended)
    return { code, out: named(out), err: named(err) } satisfies Ended
  }
  const [typescript, inRust] = [await one('TypeScript'), await one('Rust')]
  assert.deepStrictEqual(inRust, typescript)
  return inRust
}

const ENDS = /\n— completed\n/

describe('a task of althar’s own', () => {
  it('says what is wrong with what it is given, and ends with 2', async () => {
    for (const args of [
      [],
      ['/code'],
      ['/code', '--task'],
      ['/code', '--task', ' '],
      ['/code', '--task', '--agent', 'codex'],
      ['/code', '--task', 'x', '--json', 'x'],
      ['/code', '/other', '/more', '--task', 'x'],
    ])
      assert.strictEqual((await both(args)).code, 2, args.join(' '))
  })

  it('says why it doesn’t start, and ends with 1', async () => {
    const at = folder('cli-task-not')
    const places = ['--profile', join(at, 'profile'), '--worktrees', join(at, 'worktrees')]
    const nobody = await both([at, '--task', 'x', '--agent', 'nobody', ...places])
    assert.strictEqual(nobody.code, 1)
    assert.include(nobody.err, 'There is no agent nobody. The agents are claude-code, ')
    assert.strictEqual((await both([at, '--task', 'x', ...places], [], FAKED)).code, 1)
  })

  it('starts the task, says what happens as the person talks to its agent, and leaves', async () => {
    const ended = await session(
      [
        { after: ENDS, types: 'hello\n' },
        { after: ENDS, types: '\n/help\n/dance\n/allow\n/interrupt /goal\n' },
        // Once the agent has answered: what it says and what the CLI says of this come each in its own time.
        { after: '● Set an objective with /goal.', types: '/agent nobody\n' },
        { after: '! There is no agent nobody.', types: 'think\n' },
        { after: ENDS, types: 'updates\n' },
        { after: ENDS, types: 'slow\n' },
        { after: 'Starting', types: '/interrupt hello\n' },
        { after: '— ended\n', types: '' },
        { after: ENDS, types: 'slow\n' },
        { after: 'Starting', types: '/stop\n' },
        { after: '● The session ended: completed.\n', types: '/interrupt anyone there?\n' },
        { after: 'No agent is running; your message waits for one.', types: '/agent codex small\n' },
        { after: ENDS, types: '/later\n/quit\nnever read\n' },
      ],
      '--model',
      'large',
    )
    assert.strictEqual(ended.code, 0)
    assert.include(ended.out, '● claude-code (large) started.')
    assert.include(ended.out, 'No permission is waiting.')
    assert.include(ended.out, 'There is no /later.')
  })

  it('has the person answer a permission here', async () => {
    const [asks, answer] = ['run git push --force origin main\n', 'Answer with /allow or /reject [reason].']
    const ended = await session([
      { after: ENDS, types: asks },
      { after: answer, types: '/allow\n' },
      { after: ENDS, types: asks },
      { after: answer, types: '/reject not now\n' },
      { after: ENDS, types: '/quit\n' },
    ])
    assert.strictEqual(ended.code, 0)
    assert.include(ended.out, '\n  allowed\n')
    assert.include(ended.out, '\n  rejected\n')
  })

  it('leaves as the terminal closes, and as it is told to stop', async () => {
    const closed = await session([{ after: ENDS, ends: true }])
    assert.strictEqual(closed.code, 0)
    if (windows) return
    const stopped = await session([{ after: ENDS, signal: 'SIGINT' }])
    assert.strictEqual(stopped.code, 0)
    assert.include(stopped.out, '\nStopping the session…\n')
  })

  it('says how to join the work of a profile that is open', async () => {
    const at = folder('cli-task-open')
    const args = given(at)
    let second: Ended | undefined
    const does = async () => void (second = await both(args, [], FAKED))
    const first = await runs(
      'Rust',
      args,
      [
        { after: ENDS, does },
        { after: '', ends: true },
      ],
      FAKED,
    )
    assert.strictEqual(first.code, 0)
    assert.strictEqual(second?.code, 1)
    assert.include(second?.err ?? '', 'Althar is open on this profile. Join its work instead: althar inspect')
  })
})
