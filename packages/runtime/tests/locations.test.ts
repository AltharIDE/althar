import { assert, describe, it } from '@effect/vitest'

import { chosenWorktrees, databaseIn, defaultProfile, defaultWorktrees, worktreesFrom } from '../src/locations'

/** Windows, where what some tests stand on isn't (each says what). */
const windows = process.platform === 'win32'

/** A machine where only these paths are there. */
const only =
  (...paths: ReadonlyArray<string>) =>
  (path: string) =>
    paths.includes(path)

// Not on Windows: these are a Mac's and Linux's paths, and on Windows the desktop app names the profile and worktrees.
describe.skipIf(windows)('where Althar keeps things', () => {
  it('keeps the profile and worktrees in Althar’s folders, unless told otherwise', () => {
    const none = only()
    assert.strictEqual(defaultProfile({}, 'darwin', '/Users/ada', none), '/Users/ada/Library/Application Support/Althar')
    assert.strictEqual(defaultProfile({}, 'linux', '/home/ada', none), '/home/ada/.local/share/althar')
    assert.strictEqual(defaultProfile({ XDG_DATA_HOME: '/data' }, 'linux', '/home/ada', none), '/data/althar')
    assert.strictEqual(defaultProfile({ ALTHAR_PROFILE: '/p' }, 'darwin', '/Users/ada', none), '/p')
    assert.strictEqual(
      defaultProfile({ ALTHAR_PROFILE: '' }, 'darwin', '/Users/ada', none),
      '/Users/ada/Library/Application Support/Althar',
    )
    assert.strictEqual(defaultWorktrees({}, '/Users/ada', none), '/Users/ada/Althar')
    assert.strictEqual(defaultWorktrees({ ALTHAR_WORKTREES: '/w' }, '/Users/ada', none), '/w')
    assert.strictEqual(databaseIn('/p', none), '/p/althar.sqlite')
  })

  it('goes on using what Charrette left where Althar has nothing of its own yet', () => {
    const charrette = only(
      '/Users/ada/Library/Application Support/Charrette',
      '/home/ada/.local/share/charrette',
      '/Users/ada/Charrette',
      '/p/charrette.sqlite',
    )
    assert.strictEqual(defaultProfile({}, 'darwin', '/Users/ada', charrette), '/Users/ada/Library/Application Support/Charrette')
    assert.strictEqual(defaultProfile({}, 'linux', '/home/ada', charrette), '/home/ada/.local/share/charrette')
    assert.strictEqual(defaultWorktrees({}, '/Users/ada', charrette), '/Users/ada/Charrette')
    assert.strictEqual(databaseIn('/p', charrette), '/p/charrette.sqlite')
    // Once Althar has its own, Charrette's are left alone.
    const both = only(
      '/Users/ada/Library/Application Support/Althar',
      '/Users/ada/Library/Application Support/Charrette',
      '/p/althar.sqlite',
      '/p/charrette.sqlite',
    )
    assert.strictEqual(defaultProfile({}, 'darwin', '/Users/ada', both), '/Users/ada/Library/Application Support/Althar')
    assert.strictEqual(databaseIn('/p', both), '/p/althar.sqlite')
  })
})

describe('where new tasks’ folders go, as the app and the command line both read it', () => {
  it('reads the folder chosen in the app’s Settings from the profile, and nothing from a file it can’t', () => {
    const kept = (text: string) => () => text
    assert.strictEqual(chosenWorktrees('/p', kept('{"taskFolders":"/Volumes/SSD/Althar"}')), '/Volumes/SSD/Althar')
    assert.strictEqual(chosenWorktrees('/p', kept('{"taskFolders":"D:\\\\Althar"}')), windows ? 'D:\\Althar' : null)
    assert.strictEqual(chosenWorktrees('/p', kept('{"taskFolders":null}')), null)
    assert.strictEqual(chosenWorktrees('/p', kept('not json')), null)
    assert.strictEqual(
      chosenWorktrees('/p', () => {
        throw new Error('ENOENT')
      }),
      null,
    )
  })

  it('goes by ALTHAR_WORKTREES, then the chosen folder where it is there, then the default', () => {
    const there = only('/Volumes/SSD/Althar')
    assert.deepStrictEqual(worktreesFrom({ ALTHAR_WORKTREES: '/w' }, '/Volumes/SSD/Althar', '/d', there), {
      folder: '/w',
      from: 'environment',
    })
    assert.deepStrictEqual(worktreesFrom({}, '/Volumes/SSD/Althar', '/d', there), { folder: '/Volumes/SSD/Althar', from: 'setting' })
    // A drive not connected is never made: new tasks' folders go to the default until it is back.
    assert.deepStrictEqual(worktreesFrom({}, '/Volumes/Gone/Althar', '/d', there), { folder: '/d', from: 'default' })
    assert.deepStrictEqual(worktreesFrom({ ALTHAR_WORKTREES: '' }, null, '/d', there), { folder: '/d', from: 'default' })
  })
})
