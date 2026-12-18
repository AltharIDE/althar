import { describe, expect, it } from 'vitest'

import { type Placed, takePlace, windowPlaces } from '../../../src/main/windows/windowPlaces'

/**
 * A window as taking a place sees it: where it is, how it stands, and what was done to it, in order. Full screen takes
 * a moment, as the system's transition does: asked for, it is only had once `entered` or `left` says so.
 */
const windowAt = (
  name: string,
  at: Electron.Rectangle,
  { maximized = false, full = false, minimized = false }: { maximized?: boolean; full?: boolean; minimized?: boolean } = {},
) => {
  const done: string[] = []
  let bounds = at
  const listeners = { 'enter-full-screen': [] as (() => void)[], 'leave-full-screen': [] as (() => void)[] }
  const transition = (into: boolean, event: keyof typeof listeners) => () => {
    full = into
    for (const listener of listeners[event].splice(0)) listener()
  }
  const window: Placed & { done: string[]; entered: () => void; left: () => void; bounds: () => Electron.Rectangle } = {
    done,
    bounds: () => bounds,
    entered: transition(true, 'enter-full-screen'),
    left: transition(false, 'leave-full-screen'),
    getBounds: () => bounds,
    getNormalBounds: () => (maximized || full ? { x: 40, y: 30, width: 1100, height: 760 } : bounds),
    setBounds: (next) => {
      bounds = next
      done.push(`${name}:bounds ${next.x},${next.y} ${next.width}×${next.height}`)
    },
    isMaximized: () => maximized,
    maximize: () => {
      maximized = true
      done.push(`${name}:maximize`)
    },
    unmaximize: () => {
      maximized = false
      done.push(`${name}:unmaximize`)
    },
    isMinimized: () => minimized,
    restore: () => {
      minimized = false
      done.push(`${name}:restore`)
    },
    isFullScreen: () => full,
    setFullScreen: (on) => done.push(`${name}:full ${on ? 'on' : 'off'}`),
    show: () => done.push(`${name}:show`),
    showInactive: () => done.push(`${name}:show inactive`),
    focus: () => done.push(`${name}:focus`),
    hide: () => done.push(`${name}:hide`),
    once: (event: keyof typeof listeners, listener: () => void) => {
      listeners[event].push(listener)
    },
  }
  return window
}

const AT = { x: 120, y: 80, width: 1280, height: 840 }

describe('a workspace’s window taking another’s place', () => {
  it('shows where the other was, at its size, in front, before the other hides', () => {
    const local = windowAt('local', AT)
    const studio = windowAt('studio', { x: 0, y: 0, width: 900, height: 600 })
    takePlace(local, studio, false)
    expect([...studio.done, ...local.done]).toEqual(['studio:bounds 120,80 1280×840', 'studio:show', 'studio:focus', 'local:hide'])
    expect(studio.bounds()).toEqual(AT)
  })

  it('is maximized where the other was, keeping its size for when it is restored', () => {
    const local = windowAt('local', { x: 0, y: 0, width: 1920, height: 1080 }, { maximized: true })
    const studio = windowAt('studio', AT)
    takePlace(local, studio, false)
    expect(studio.done).toEqual(['studio:bounds 40,30 1100×760', 'studio:maximize', 'studio:show', 'studio:focus'])
  })

  it('isn’t maximized where the other wasn’t, nor minimized from before', () => {
    const local = windowAt('local', AT)
    const studio = windowAt('studio', AT, { maximized: true, minimized: true })
    takePlace(local, studio, false)
    expect(studio.done.slice(0, 3)).toEqual(['studio:restore', 'studio:unmaximize', 'studio:bounds 120,80 1280×840'])
  })

  it('takes full screen from the other, which hides once it has left it, as a hidden window can’t leave its own space', () => {
    const local = windowAt('local', AT, { full: true })
    const studio = windowAt('studio', AT)
    takePlace(local, studio, false)
    expect(studio.done).toEqual(['studio:bounds 40,30 1100×760', 'studio:show', 'studio:focus', 'studio:full on'])
    expect(local.done).toEqual(['local:full off'])
    local.left()
    expect(local.done).toEqual(['local:full off', 'local:hide'])
  })

  it('stays shown where the person came back to it before it had left full screen, which it takes back from the other', () => {
    const local = windowAt('local', AT, { full: true })
    const studio = windowAt('studio', AT)
    const away = new Set(['local'])
    takePlace(local, studio, false, () => away.has('local'))
    // Back to This Mac at once: studio is still entering full screen, and This Mac still leaving it.
    away.delete('local')
    away.add('studio')
    takePlace(studio, local, false, () => away.has('studio'))
    local.left()
    local.entered()
    studio.entered()
    studio.left()
    expect(local.done).toEqual(['local:full off', 'local:bounds 40,30 1100×760', 'local:show', 'local:focus', 'local:full on'])
    expect(studio.done).toEqual([
      'studio:bounds 40,30 1100×760',
      'studio:show',
      'studio:focus',
      'studio:full on',
      'studio:full off',
      'studio:hide',
    ])
  })

  it('takes no focus in a quiet run', () => {
    const local = windowAt('local', AT)
    const studio = windowAt('studio', AT)
    takePlace(local, studio, true)
    expect(studio.done).toEqual(['studio:bounds 120,80 1280×840', 'studio:show inactive'])
  })
})

describe('which windows share a place', () => {
  it('has a window opened beside another coming, neither shown nor parked, until it has drawn and takes the place', () => {
    const places = windowPlaces<string>()
    places.add('local')
    places.add('studio', 'local')
    expect(places.isComing('studio')).toBe(true)
    expect(places.isParked('studio')).toBe(false)
    expect(places.isShown('studio')).toBe(false)
    expect(places.isShown('local')).toBe(true)
    expect(places.shownBy('studio')).toBe('local')
    expect(places.behind('local')).toBeUndefined()
    expect(places.ready('studio')).toBe('local')
    places.shown('studio', 'local')
    expect(places.isShown('studio')).toBe(true)
    expect(places.isParked('local')).toBe(true)
    expect(places.shownBy('local')).toBe('studio')
    expect(places.together('local', 'studio')).toBe(true)
  })

  it('still has a window picked again as it draws take the place once drawn', () => {
    const places = windowPlaces<string>()
    places.add('local')
    places.add('studio', 'local')
    places.ask('studio', 'local')
    expect(places.isComing('studio')).toBe(true)
    expect(places.ready('studio')).toBe('local')
  })

  it('parks a window still drawing once drawn where a later pick overtook it, the later taking the place', () => {
    const places = windowPlaces<string>()
    places.add('local')
    places.add('studio', 'local')
    places.add('cloud', 'local')
    expect(places.ready('studio')).toBeUndefined()
    expect(places.isParked('studio')).toBe(true)
    expect(places.ready('cloud')).toBe('local')
    places.shown('cloud', 'local')
    // Back from the cloud goes to This Mac, where the person was, not studio, which they never saw.
    expect(places.behind('cloud')).toBe('local')
  })

  it('parks a window overtaken that draws after the later pick has taken the place', () => {
    const places = windowPlaces<string>()
    places.add('local')
    places.add('studio', 'local')
    places.add('cloud', 'local')
    expect(places.ready('cloud')).toBe('local')
    places.shown('cloud', 'local')
    expect(places.ready('studio')).toBeUndefined()
    expect(places.isParked('studio')).toBe(true)
    expect(places.shownBy('studio')).toBe('cloud')
    expect(places.behind('cloud')).toBe('local')
  })

  it('parks a window still drawing once drawn where the person went to a parked one first', () => {
    const places = windowPlaces<string>()
    places.add('local')
    places.add('cloud', 'local')
    places.ready('cloud')
    places.shown('cloud', 'local')
    places.shown('local', 'cloud')
    places.add('studio', 'local')
    places.shown('cloud', 'local')
    expect(places.ready('studio')).toBeUndefined()
    expect(places.isParked('studio')).toBe(true)
    expect(places.shownBy('studio')).toBe('cloud')
  })

  it('parks a window still drawing once drawn where a later pick brought forward a window shown elsewhere', () => {
    const places = windowPlaces<string>()
    places.add('local')
    places.add('cloud')
    places.add('studio', 'local')
    // The person picks the cloud, shown beside: This Mac's window stays as it is, and studio waits behind it.
    places.overtake('local')
    expect(places.ready('studio')).toBeUndefined()
    expect(places.isParked('studio')).toBe(true)
    expect(places.isShown('local')).toBe(true)
    expect(places.shownBy('studio')).toBe('local')
    // Picked again later, from its menu, it comes out from behind as any parked window does.
    expect(places.behind('local')).toBe('studio')
  })

  it('has a window still drawing that was asked for apart show on its own once drawn', () => {
    const places = windowPlaces<string>()
    places.add('local')
    places.add('studio', 'local')
    places.apart('studio')
    expect(places.isComing('studio')).toBe(false)
    expect(places.ready('studio')).toBeUndefined()
    expect(places.isShown('studio')).toBe(true)
    expect(places.together('local', 'studio')).toBe(false)
  })

  it('has a window still drawing asked for from another window take that one’s place instead', () => {
    const places = windowPlaces<string>()
    places.add('local')
    places.add('studio', 'local')
    places.add('apart')
    places.ask('studio', 'apart')
    expect(places.together('studio', 'local')).toBe(false)
    expect(places.ready('studio')).toBe('apart')
  })

  it('closes a window still drawing with the window shown in its place', () => {
    const places = windowPlaces<string>()
    places.add('local')
    places.add('studio', 'local')
    expect(places.gone('studio')).toEqual([])
    places.add('studio', 'local')
    expect(places.gone('local')).toEqual(['studio'])
  })

  it('asks nothing of a window that isn’t coming', () => {
    const places = windowPlaces<string>()
    places.add('local')
    places.add('apart')
    places.ask('apart', 'local')
    expect(places.together('apart', 'local')).toBe(false)
    expect(places.ready('apart')).toBeUndefined()
    expect(places.isShown('apart')).toBe(true)
  })

  it('moves a window parked in one place to another it’s asked into', () => {
    const places = windowPlaces<string>()
    places.add('local')
    places.add('studio', 'local')
    places.shown('studio', 'local')
    // Another window on the screen, apart: the person asks for This Mac there.
    places.add('cloud')
    places.shown('local', 'cloud')
    expect(places.together('local', 'cloud')).toBe(true)
    expect(places.together('local', 'studio')).toBe(false)
    expect(places.isParked('cloud')).toBe(true)
    expect(places.shownBy('cloud')).toBe('local')
    // What it left still has its own window shown.
    expect(places.isParked('studio')).toBe(false)
  })

  it('says the windows parked behind one the person closed, which go with it, and none for a parked one that closed', () => {
    const places = windowPlaces<string>()
    places.add('local')
    places.add('studio', 'local')
    places.shown('studio', 'local')
    places.add('cloud', 'studio')
    places.shown('cloud', 'studio')
    expect(places.gone('studio')).toEqual([])
    expect(places.gone('cloud')).toEqual(['local'])
    expect(places.isParked('local')).toBe(true)
    expect(places.gone('local')).toEqual([])
  })

  it('takes a window out to a place of its own, shown, as one opened apart', () => {
    const places = windowPlaces<string>()
    places.add('local')
    places.add('studio', 'local')
    places.shown('studio', 'local')
    places.apart('local')
    expect(places.isParked('local')).toBe(false)
    expect(places.together('local', 'studio')).toBe(false)
    expect(places.shownBy('local')).toBeUndefined()
    expect(places.gone('studio')).toEqual([])
  })

  it('goes back to the window shown there most lately, and to none where nothing is parked behind', () => {
    const places = windowPlaces<string>()
    places.add('local')
    places.add('studio', 'local')
    places.shown('studio', 'local')
    places.add('cloud', 'studio')
    places.shown('cloud', 'studio')
    expect(places.behind('cloud')).toBe('studio')
    // Back to This Mac from the cloud: then studio is behind it, shown after it.
    places.shown('local', 'cloud')
    expect(places.behind('local')).toBe('cloud')
    places.add('apart')
    expect(places.behind('apart')).toBeUndefined()
  })

  it('has a window shown in itself where it takes the place it already has', () => {
    const places = windowPlaces<string>()
    places.add('local')
    places.shown('local', 'local')
    expect(places.isParked('local')).toBe(false)
    expect(places.gone('local')).toEqual([])
  })
})
