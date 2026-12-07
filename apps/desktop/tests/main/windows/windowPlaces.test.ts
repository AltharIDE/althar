import { describe, expect, it } from 'vitest'

import { type Placed, takePlace, windowPlaces } from '../../../src/main/windows/windowPlaces'

/** A window as taking a place sees it: where it is, how it stands, and what was done to it, in order. */
const windowAt = (
  name: string,
  at: Electron.Rectangle,
  { maximized = false, full = false, minimized = false }: { maximized?: boolean; full?: boolean; minimized?: boolean } = {},
) => {
  const done: string[] = []
  let bounds = at
  let leaving: (() => void) | undefined
  const window: Placed & { done: string[]; leave: () => void; bounds: () => Electron.Rectangle } = {
    done,
    bounds: () => bounds,
    leave: () => leaving?.(),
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
    setFullScreen: (on) => {
      full = on
      done.push(`${name}:full ${on ? 'on' : 'off'}`)
    },
    show: () => done.push(`${name}:show`),
    showInactive: () => done.push(`${name}:show inactive`),
    focus: () => done.push(`${name}:focus`),
    hide: () => done.push(`${name}:hide`),
    once: (_event, listener) => {
      leaving = listener
    },
  }
  return window
}

const AT = { x: 120, y: 80, width: 1280, height: 840 }

describe('a home’s window taking another’s place', () => {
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
    local.leave()
    expect(local.done).toEqual(['local:full off', 'local:hide'])
  })

  it('takes no focus in a quiet run', () => {
    const local = windowAt('local', AT)
    const studio = windowAt('studio', AT)
    takePlace(local, studio, true)
    expect(studio.done).toEqual(['studio:bounds 120,80 1280×840', 'studio:show inactive'])
  })
})

describe('which windows share a place', () => {
  it('parks a window opened beside another until it takes the place, and the other after', () => {
    const places = windowPlaces<string>()
    places.add('local')
    places.add('studio', 'local')
    expect(places.isParked('studio')).toBe(true)
    expect(places.isParked('local')).toBe(false)
    expect(places.shownBy('studio')).toBe('local')
    places.shown('studio', 'local')
    expect(places.isParked('studio')).toBe(false)
    expect(places.isParked('local')).toBe(true)
    expect(places.shownBy('local')).toBe('studio')
    expect(places.together('local', 'studio')).toBe(true)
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
