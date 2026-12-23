import { chmodSync, mkdirSync, mkdtempSync, realpathSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { afterEach, describe, expect, it } from 'vitest'

import {
  checkPick,
  crumbsOf,
  earlierWith,
  inside,
  MARK,
  makeFolder,
  shownAt,
  stateOf,
  tasksIn,
} from '../../../../src/main/places/taskFolders'

const made: string[] = []
const scratch = () => {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), 'althar-task-folders-')))
  made.push(dir)
  return dir
}
afterEach(() => {
  for (const dir of made.splice(0)) chmodSync(dir, 0o755)
})

/** A workspace with a profile in it, and a drive beside it: as a person's computer has them. */
const computer = () => {
  const root = scratch()
  const home = join(root, 'home')
  const profile = join(home, 'profile')
  const drive = join(root, 'drive')
  for (const dir of [home, profile, drive]) mkdirSync(dir, { recursive: true })
  return { root, home, profile, drive, places: { home, profile, known: [join(home, 'Althar')], platform: process.platform } }
}

describe('where task folders go, on every platform', () => {
  it('says a place as a file manager does: the folder above, then its own', () => {
    expect(crumbsOf('/Volumes/Studio SSD/Althar', '/Users/sam', 'darwin')).toEqual(['Studio SSD', 'Althar'])
    expect(crumbsOf('/Users/sam/Althar', '/Users/sam', 'darwin')).toEqual(['Home', 'Althar'])
    expect(crumbsOf('D:\\Althar', 'C:\\Users\\sam', 'win32')).toEqual(['D:', 'Althar'])
    expect(crumbsOf('C:\\Users\\sam\\Althar', 'C:\\Users\\sam', 'win32')).toEqual(['Home', 'Althar'])
    expect(crumbsOf('/media/sam/data/Althar', '/home/sam', 'linux')).toEqual(['data', 'Althar'])
    expect(crumbsOf('/Althar', '/home/sam', 'linux')).toEqual(['/', 'Althar'])
  })

  it('shows a folder under home from ~ off Windows, and as it is on Windows', () => {
    expect(shownAt('/home/sam/Althar', '/home/sam', 'linux')).toBe('~/Althar')
    expect(shownAt('/mnt/data/Althar', '/home/sam', 'linux')).toBe('/mnt/data/Althar')
    expect(shownAt('C:\\Users\\sam\\Althar', 'C:\\Users\\sam', 'win32')).toBe('C:\\Users\\sam\\Althar')
  })

  it('tells a folder inside another by each platform’s rules, case and all', () => {
    expect(inside('D:\\Work\\Althar', 'd:\\work', 'win32')).toBe(true)
    expect(inside('D:\\Workshop', 'D:\\Work', 'win32')).toBe(false)
    expect(inside('/Users/Sam/althar', '/users/sam', 'darwin')).toBe(true)
    expect(inside('/home/Sam/althar', '/home/sam', 'linux')).toBe(false)
  })

  it('remembers earlier places newest first, each once, never the one in use, at most five', () => {
    expect(earlierWith(['/a', '/b'], '/c', '/a', 'linux')).toEqual(['/c', '/b'])
    expect(earlierWith(['/a', '/b', '/c', '/d', '/e'], '/f', '/g', 'linux')).toHaveLength(5)
    expect(earlierWith(['/A'], '/a', '/b', 'darwin')).toEqual(['/a'])
  })
})

describe('a folder the person picks', () => {
  it('gets a folder named Althar made in it, so a folder of theirs is never taken as Althar’s', async () => {
    const { drive, places } = computer()
    writeFileSync(join(drive, 'notes.txt'), 'mine')
    expect(await checkPick(drive, places)).toEqual({ folder: join(drive, 'Althar') })
  })

  it('is used as it is where it is named Althar and empty, or holds Althar’s mark', async () => {
    const { drive, places } = computer()
    const empty = join(drive, 'Althar')
    mkdirSync(empty)
    expect(await checkPick(empty, places)).toEqual({ folder: empty })
    await makeFolder(empty)
    writeFileSync(join(empty, 'more.txt'), 'x')
    expect(await checkPick(empty, places)).toEqual({ folder: empty })
  })

  it('is refused where its Althar folder already holds what isn’t Althar’s', async () => {
    const { drive, places } = computer()
    mkdirSync(join(drive, 'Althar'))
    writeFileSync(join(drive, 'Althar', 'theirs.txt'), 'x')
    // Named Althar but not Althar's: a folder named Althar is made inside it instead.
    expect(await checkPick(join(drive, 'Althar'), places)).toEqual({ folder: join(drive, 'Althar', 'Althar') })
    expect(await checkPick(drive, places)).toMatchObject({ refused: expect.stringContaining('already holds files') })
  })

  it('is refused in a git repository, in Althar’s own data, and in a toolchain’s folder', async () => {
    const { home, profile, drive, places } = computer()
    mkdirSync(join(drive, 'code', '.git'), { recursive: true })
    mkdirSync(join(drive, 'code', 'src'))
    mkdirSync(join(home, '.bun'))
    expect(await checkPick(join(drive, 'code', 'src'), places)).toMatchObject({ refused: expect.stringContaining('git repository') })
    expect(await checkPick(profile, places)).toMatchObject({ refused: expect.stringContaining('its own data') })
    expect(await checkPick(join(home, '.bun'), places)).toMatchObject({ refused: expect.stringContaining('tools agents run') })
  })

  it.skipIf(process.platform === 'win32')(
    'is judged where it really is, links followed: a linked pick into a checkout or Althar’s data is refused',
    async () => {
      const { root, profile, drive, places } = computer()
      mkdirSync(join(drive, 'code', '.git'), { recursive: true })
      mkdirSync(join(drive, 'code', 'empty'))
      symlinkSync(join(drive, 'code', 'empty'), join(root, 'looks-unrelated'))
      expect(await checkPick(join(root, 'looks-unrelated'), places)).toMatchObject({ refused: expect.stringContaining('git repository') })
      mkdirSync(join(profile, 'spare'))
      symlinkSync(join(profile, 'spare'), join(root, 'also-unrelated'))
      expect(await checkPick(join(root, 'also-unrelated'), places)).toMatchObject({ refused: expect.stringContaining('its own data') })
    },
  )

  it.skipIf(process.platform === 'win32')('is refused where the Althar folder in it is a link, wherever it leads', async () => {
    const { profile, drive, places } = computer()
    mkdirSync(join(profile, 'empty'))
    symlinkSync(join(profile, 'empty'), join(drive, 'Althar'))
    expect(await checkPick(drive, places)).toMatchObject({ refused: expect.stringContaining('is a link') })
  })

  it.skipIf(process.platform === 'win32' || process.getuid?.() === 0)('is refused where Althar can’t write in it', async () => {
    const { drive, places } = computer()
    chmodSync(drive, 0o555)
    expect(await checkPick(drive, places)).toMatchObject({ refused: expect.stringContaining('can’t write') })
  })

  it.skipIf(process.platform === 'win32')(
    'passes nothing on from a place approved before that a link has since taken the place of',
    async () => {
      const { root, drive, places } = computer()
      // Approved once: <drive>/old/Althar. Now <drive>/old is a link to a folder of someone else's files.
      const theirs = join(root, 'theirs')
      mkdirSync(join(theirs, 'Althar'), { recursive: true })
      writeFileSync(join(theirs, 'Althar', 'private.txt'), 'x')
      symlinkSync(theirs, join(drive, 'old'))
      const approved = { ...places, known: [...places.known, join(drive, 'old', 'Althar')] }
      expect(await checkPick(join(drive, 'old'), approved)).toMatchObject({ refused: expect.stringContaining('already holds files') })
    },
  )

  it.skipIf(process.platform === 'win32')('still refuses a place approved before where it is now in Althar’s data', async () => {
    const { profile, places } = computer()
    const inside = join(profile, 'Althar')
    mkdirSync(inside)
    expect(await checkPick(profile, { ...places, known: [...places.known, inside] })).toMatchObject({
      refused: expect.stringContaining('its own data'),
    })
  })

  it.skipIf(process.platform === 'win32')('takes a chosen folder replaced by a link, or whose mark is a link, as not there', async () => {
    const { home, drive, root } = computer()
    const elsewhere = join(root, 'elsewhere')
    await makeFolder(elsewhere)
    symlinkSync(elsewhere, join(drive, 'Althar'))
    const state = await stateOf({
      chosen: join(drive, 'Althar'),
      env: undefined,
      fallback: join(home, 'Althar'),
      earlier: [],
      sandboxed: false,
      home,
      platform: process.platform,
    })
    expect(state.problem).toBe('missing')
  })

  it('takes an earlier place back as it is', async () => {
    const { home, places } = computer()
    mkdirSync(join(home, 'Althar', 'project', 'task'), { recursive: true })
    expect(await checkPick(home, places)).toEqual({ folder: join(home, 'Althar') })
  })
})

/** A folder under home as the row shows it: from ~ on macOS and Linux, as it is on Windows. */
const homeShown = (home: string, ...rest: string[]) => (process.platform === 'win32' ? join(home, ...rest) : ['~', ...rest].join('/'))

describe('the state the row shows', () => {
  it('counts the tasks’ folders in a place, leaving out what Althar keeps beside them', async () => {
    const place = scratch()
    for (const dir of ['p/one', 'p/two', 'p/.coordinator', 'q/three', '.runs/x']) mkdirSync(join(place, dir), { recursive: true })
    expect(await tasksIn(place)).toBe(3)
    expect(await tasksIn(join(place, 'gone'))).toBe(0)
  })

  it('takes a chosen folder without Althar’s mark, as a drive’s empty mount point, as not there', async () => {
    const { home, drive } = computer()
    const mountPoint = join(drive, 'Althar')
    mkdirSync(mountPoint)
    const state = await stateOf({
      chosen: mountPoint,
      env: undefined,
      fallback: join(home, 'Althar'),
      earlier: [],
      sandboxed: false,
      home,
      platform: process.platform,
    })
    expect(state).toMatchObject({ problem: 'missing', inUse: homeShown(home, 'Althar') })
  })

  it('sends new tasks to the default while the chosen folder isn’t there, and says why', async () => {
    const { home, drive } = computer()
    const fallback = join(home, 'Althar')
    mkdirSync(join(fallback, 'p', 'task'), { recursive: true })
    const state = await stateOf({
      chosen: join(drive, 'unplugged', 'Althar'),
      env: undefined,
      fallback,
      earlier: [fallback],
      sandboxed: false,
      home,
      platform: process.platform,
    })
    expect(state).toMatchObject({ from: 'setting', problem: 'missing', inUse: homeShown(home, 'Althar'), disk: null })
    // Where new tasks go now isn't an earlier place.
    expect(state.earlier).toEqual([])
  })

  it('lists earlier places that still hold tasks’ folders, and says when the environment decides', async () => {
    const { home, drive } = computer()
    const fallback = join(home, 'Althar')
    mkdirSync(join(fallback, 'p', 'task'), { recursive: true })
    const chosen = join(drive, 'Althar')
    await makeFolder(chosen)
    const moved = await stateOf({
      chosen,
      env: undefined,
      fallback,
      earlier: [fallback],
      sandboxed: false,
      home,
      platform: process.platform,
    })
    expect(moved).toMatchObject({
      from: 'setting',
      problem: null,
      crumbs: ['drive', 'Althar'],
      earlier: [{ folder: homeShown(home, 'Althar'), count: 1 }],
    })
    expect(moved.disk?.total).toBeGreaterThan(0)
    const told = await stateOf({ chosen, env: '/srv/tasks', fallback, earlier: [], sandboxed: false, home, platform: process.platform })
    expect(told).toMatchObject({ from: 'environment', folder: '/srv/tasks', problem: null })
  })

  it('leaves Althar’s mark in a folder it makes', async () => {
    const folder = join(scratch(), 'Althar')
    await makeFolder(folder)
    await makeFolder(folder)
    expect(await tasksIn(folder)).toBe(0)
    expect(realpathSync(join(folder, MARK))).toBeTruthy()
  })
})
