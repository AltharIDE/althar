import { describe, expect, it } from 'vitest'

import { identicon } from '../src/setup/CoAuthor/identicon'
import { bringItemIntoView, registerVirtualThread, virtualThreadIn, type VirtualThread } from '../src/lib/dom/virtual'
import { headingOf, thoughtSummary } from '../src/thread/Reasoning/summary'

const thread = (bringItem: (id: string) => boolean): VirtualThread => ({
  stops: () => [],
  topOf: () => null,
  bring: () => {},
  bringItem,
  followResize: () => {},
  subscribe: () => () => {},
})

describe('small readings', () => {
  it('mirrors a name into five rows, empty and full cells both', () => {
    for (const name of ['', 'ada', 'grace hopper']) {
      const face = identicon(name)
      expect(face).toHaveLength(5)
      for (const row of face) {
        expect(row).toEqual([row[0], row[1], row[2], row[1], row[0]])
      }
    }
    const cells = identicon('althar').flat()
    expect(cells).toContain(true)
    expect(cells).toContain(false)
  })

  it('keeps the thread that is showing, and brings an item into view from whichever one holds it', () => {
    const scroller = document.createElement('div')
    const other = document.createElement('div')
    const first = thread(() => false)
    const second = thread((id) => id === 'there')
    const dropFirst = registerVirtualThread(scroller, first)
    registerVirtualThread(scroller, second)
    dropFirst()
    expect(virtualThreadIn(scroller)).toBe(second)
    expect(virtualThreadIn(null)).toBeUndefined()
    expect(bringItemIntoView('missing')).toBe(false)
    expect(bringItemIntoView('there')).toBe(true)
    const dropOther = registerVirtualThread(other, first)
    dropOther()
    expect(virtualThreadIn(other)).toBeUndefined()
  })

  it('takes a heading only when the whole line is one, and a first sentence otherwise', () => {
    expect(headingOf('**has * inside**')).toBeNull()
    expect(headingOf('**Done**:')).toBe('Done')
    expect(headingOf('## Ship:')).toBe('Ship')
    expect(headingOf('**:')).toBeNull()
    expect(thoughtSummary('Okay, the store holds it.')).toBe('The store holds it')
    expect(thoughtSummary('   ')).toBe('')
    expect(thoughtSummary('no ending here')).toBe('No ending here')
    expect(thoughtSummary('A'.repeat(100))).toBe(`${'A'.repeat(89)}…`)
  })
})
