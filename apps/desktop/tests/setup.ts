import { deadline } from '@althar/testing'
import { forgetAllHalfWritten } from '@althar/ui/lib'
import { cleanup, configure } from '@testing-library/react'
import { afterEach, beforeEach } from 'vitest'

import { forgetArrived } from '../src/renderer/features/board/arrived'
import { forgetFolds } from '../src/renderer/features/board/folds'
import { forgetRunningOrder } from '../src/renderer/features/board/runningOrder'
import { forgetPages } from '../src/renderer/features/browser/pages'
import { forgetHiddenCards } from '../src/renderer/features/project/hiddenCards'
import { welcome } from '../src/renderer/features/start/welcome'
import { forgetChosenFaces } from '../src/renderer/features/task/chosenFaces'
import { forgetSessions } from '../src/renderer/shared/dictation/sessions'
import { forgetDrafts } from '../src/renderer/shared/composer/drafts'
import { forgetUsageOpen } from '../src/renderer/shared/models/usage'

/*
 * A findBy or waitFor gives up where every other wait does, near the test's own time (@althar/testing), not after
 * testing-library's one second: what takes a second here can take four on a slower machine.
 */
beforeEach(() => {
  configure({ asyncUtilTimeout: Math.max(0, deadline() - Date.now()) })
  // The door before the welcome is passed, as on a computer that has used Althar: a test of the door meets it again (meetTheDoor).
  if (typeof window !== 'undefined') window.localStorage.setItem('althar.door', '1')
})

/*
 * jsdom lacks what the kit's components lean on in a browser; each stand-in
 * is the least that lets them run (as the kit's own test setup has them).
 */
class NoObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
  takeRecords() {
    return []
  }
}

if (typeof window !== 'undefined') {
  Object.assign(globalThis, { ResizeObserver: NoObserver, IntersectionObserver: NoObserver })
  window.matchMedia ??= (query: string) =>
    ({
      matches: false,
      media: query,
      onchange: null,
      addListener() {},
      removeListener() {},
      addEventListener() {},
      removeEventListener() {},
      dispatchEvent: () => false,
    }) as MediaQueryList
  const missing = { hasPointerCapture: () => false, setPointerCapture: () => {}, releasePointerCapture: () => {}, scrollIntoView: () => {} }
  for (const [name, value] of Object.entries(missing)) {
    if (!(name in Element.prototype)) Object.defineProperty(Element.prototype, name, { value, configurable: true })
  }
  // A selection's range measures as an element does here: as nothing, at the corner.
  if (!('getBoundingClientRect' in Range.prototype))
    Object.defineProperty(Range.prototype, 'getBoundingClientRect', { value: () => new DOMRect(), configurable: true, writable: true })
  afterEach(() => {
    cleanup()
    // What a view keeps in storage, like the person's pinned models, starts empty in each test, as do the drafts and dictation the window
    // keeps by thread, what a card has half written, the lanes and project cards it keeps where storage wouldn't take them, the pages it shows, and a welcome left on show.
    window.localStorage.clear()
    forgetChosenFaces()
    forgetFolds()
    forgetRunningOrder()
    forgetArrived()
    forgetDrafts()
    forgetAllHalfWritten()
    forgetSessions()
    forgetHiddenCards()
    forgetUsageOpen()
    forgetPages()
    welcome.end()
  })
}
