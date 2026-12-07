import { assert, describe, it } from '@effect/vitest'

import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import {
  chosenWorktrees,
  databaseIn,
  defaultProfile,
  defaultWorktrees,
  TASK_FOLDERS_MARK,
  taskRoot,
  usableRoot,
  worktreesFrom,
} from '../../../src/kit/files/locations'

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

  it('reads the actual desktop profile and disregards a relative path or a non-object setting', () => {
    const profile = mkdtempSync(join(tmpdir(), 'althar-folders-profile-'))
    try {
      const choice = join(profile, 'Task folders')
      const settings = join(profile, 'desktop.json')
      assert.isNull(chosenWorktrees(profile))
      writeFileSync(settings, JSON.stringify({ taskFolders: choice }))
      assert.strictEqual(chosenWorktrees(profile), choice)
      for (const kept of [null, 'Task folders', { taskFolders: 'Task folders' }, { taskFolders: 42 }]) {
        writeFileSync(settings, JSON.stringify(kept))
        assert.isNull(chosenWorktrees(profile))
      }
    } finally {
      rmSync(profile, { recursive: true, force: true })
    }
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

describe('where a new task’s folder goes as it is made, the drive taken out and put back with no one looking', () => {
  it('uses a new choice immediately while the previous drive is still marked missing', () => {
    const looked: string[] = []
    const roots = taskRoot(
      '/default',
      '/unplugged',
      () => 100,
      (folder) => {
        looked.push(folder)
        return folder === '/connected'
      },
    )
    assert.strictEqual(roots.root(), '/default')
    roots.choose('/connected')
    assert.strictEqual(roots.chosen, '/connected')
    assert.strictEqual(roots.root(), '/connected')
    assert.deepStrictEqual(looked, ['/unplugged', '/connected'])
  })

  it('checks the chosen folder for each new task: a drive taken out just after a check that found it is found gone by the next', () => {
    let plugged = true
    let clock = 0
    let checks = 0
    const roots = taskRoot(
      '/default',
      '/Volumes/SSD/Althar',
      () => clock,
      () => (checks++, plugged),
      2000,
    )
    assert.strictEqual(roots.root(), '/Volumes/SSD/Althar')
    plugged = false
    // The very next task, at once: a check that found it usable is never kept.
    assert.strictEqual(roots.root(), '/default')
    // Gone, it isn't looked for again on every read for a while...
    const before = checks
    assert.strictEqual(roots.root(), '/default')
    assert.strictEqual(checks, before)
    // ...and is found again once it is back.
    plugged = true
    clock = 2500
    assert.strictEqual(roots.root(), '/Volumes/SSD/Althar')
    roots.choose(null)
    assert.strictEqual(roots.root(), '/default')
  })

  it('takes as usable only a folder Althar made, with its mark: never a mount point’s empty folder', () => {
    // As Settings keeps a choice: where the disk has it, links followed.
    const place = realpathSync(mkdtempSync(join(tmpdir(), 'althar-root-')))
    const mountPoint = join(place, 'Althar')
    mkdirSync(mountPoint)
    assert.isFalse(usableRoot(mountPoint))
    writeFileSync(join(mountPoint, TASK_FOLDERS_MARK), '')
    assert.isTrue(usableRoot(mountPoint))
    assert.isFalse(usableRoot(join(place, 'gone')))
  })

  it.skipIf(windows)('takes as unusable an approved folder something has since put a link in place of, or whose mark is a link', () => {
    const place = realpathSync(mkdtempSync(join(tmpdir(), 'althar-root-')))
    const elsewhere = join(place, 'elsewhere')
    mkdirSync(elsewhere)
    writeFileSync(join(elsewhere, TASK_FOLDERS_MARK), '')
    // The approved folder, replaced by a link to another that carries a mark.
    const approved = join(place, 'Althar')
    symlinkSync(elsewhere, approved)
    assert.isFalse(usableRoot(approved))
    // A folder above it replaced by a link: the folder isn't where the disk has it.
    symlinkSync(place, join(place, 'above'))
    assert.isFalse(usableRoot(join(place, 'above', 'elsewhere')))
    // A mark that is a link to a file somewhere else.
    const marked = join(place, 'marked')
    mkdirSync(marked)
    symlinkSync(join(elsewhere, TASK_FOLDERS_MARK), join(marked, TASK_FOLDERS_MARK))
    assert.isFalse(usableRoot(marked))
    assert.isTrue(usableRoot(elsewhere))
  })
})
