import { afterEach, describe, expect, it, vi } from 'vitest'

import {
  answerPress,
  arrive,
  flyIn,
  holdBack,
  holdHeight,
  inView,
  land,
  letGo,
  ringCard,
  type Box,
} from '../../../src/primitives/MergeFeel/feel'

const media = (matches: boolean) => {
  window.matchMedia = () => ({ matches }) as MediaQueryList
}

const rect = (box: Partial<DOMRect>): DOMRect =>
  ({ top: 0, left: 0, bottom: 0, right: 0, width: 0, height: 0, x: 0, y: 0, toJSON: () => ({}), ...box }) as DOMRect

const animation = () => ({ finished: Promise.resolve(), cancel: vi.fn() }) as unknown as Animation

describe('what a merge feels like', () => {
  afterEach(() => {
    document.body.replaceChildren()
    vi.restoreAllMocks()
    Reflect.deleteProperty(Element.prototype, 'animate')
  })

  it('does nothing that moves where the element cannot animate', () => {
    media(false)
    const card = document.createElement('div')
    const layer = document.createElement('div')
    const target = document.createElement('div')
    document.body.append(layer, card, target)
    expect(holdBack(target)).toBeNull()
    answerPress(card, null, null)
    land(card, layer, target, true, 0, 'spark')
    ringCard(card, layer, 'ring')
    arrive(target, null)
    expect(layer.childElementCount).toBe(0)
  })

  it('answers a press, lands, and gathers into a dot where motion is allowed', async () => {
    media(false)
    const animated = vi.fn(() => animation())
    Element.prototype.animate = animated
    vi.spyOn(window, 'requestAnimationFrame').mockImplementation((callback) => {
      callback(0)
      return 1
    })
    const layer = document.createElement('div')
    const card = document.createElement('div')
    const target = document.createElement('div')
    const ring = document.createElement('div')
    const check = document.createElementNS('http://www.w3.org/2000/svg', 'svg')
    check.append(document.createElementNS('http://www.w3.org/2000/svg', 'path'))
    target.append(check)
    target.dataset.mergeTarget = 'words'
    document.body.append(layer, card, target)
    layer.getBoundingClientRect = () => rect({ width: 40, height: 20 })
    card.getBoundingClientRect = () => rect({ left: 4, top: 6, width: 30, height: 16, right: 34, bottom: 22 })
    answerPress(card, ring, check)
    answerPress(card, null, check)
    const held = holdBack(target)
    expect(held).not.toBeNull()
    arrive(target, held)
    delete target.dataset.mergeTarget
    arrive(target, null)
    land(card, layer, target, false, 0, 'spark')
    target.dataset.mergeTarget = 'words'
    land(card, layer, target, true, 0, 'spark')
    delete target.dataset.mergeTarget
    land(card, layer, target, true, 0, 'spark')
    ringCard(card, layer, 'ring')
    const from: Box = { x: 0, y: 0, w: 100, h: 40 }
    await flyIn(
      layer,
      from,
      { background: 'black', color: 'white', radius: '4px' },
      { x: 0, y: 10, size: 6 },
      { ghost: 'ghost', dot: 'dot' },
    )
    await flyIn(
      layer,
      from,
      { background: 'black', color: 'white', radius: '4px' },
      { x: 200, y: 10, size: 6 },
      { ghost: 'ghost', dot: 'dot' },
    )
    expect(animated).toHaveBeenCalled()
    expect(layer.querySelectorAll('.spark, .ring, .ghost, .dot').length).toBe(0)
  })

  it('fades in place when less motion is asked for', async () => {
    media(true)
    Element.prototype.animate = () => animation()
    const layer = document.createElement('div')
    const card = document.createElement('div')
    const target = document.createElement('div')
    target.dataset.mergeTarget = 'words'
    document.body.append(layer, card, target)
    answerPress(card, document.createElement('div'), target)
    land(card, layer, target, true, 0, 'spark')
    arrive(target, null)
    ringCard(card, layer, 'ring')
    await flyIn(
      layer,
      { x: 0, y: 0, w: 20, h: 10 },
      { background: 'black', color: 'white', radius: '4px' },
      { x: 4, y: 4, size: 4 },
      { ghost: 'ghost', dot: 'dot' },
    )
    expect(layer.querySelector('.spark')).toBeNull()
  })

  it('says whether a card is in view, and keeps its height only while the pointer is on it', () => {
    const card = document.createElement('div')
    document.body.append(card)
    Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => 'hidden' })
    expect(inView(card)).toBe(false)
    Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => 'visible' })
    card.getBoundingClientRect = () => rect({ top: -20, bottom: -1, left: 0, right: 10 })
    expect(inView(card)).toBe(false)
    card.getBoundingClientRect = () => rect({ top: 1, bottom: 20, left: -30, right: -1 })
    expect(inView(card)).toBe(false)
    card.getBoundingClientRect = () => rect({ top: window.innerHeight, bottom: window.innerHeight + 8, left: 1, right: 8 })
    expect(inView(card)).toBe(false)
    card.getBoundingClientRect = () => rect({ top: 1, bottom: 20, left: 1, right: 20 })
    expect(inView(card)).toBe(true)

    Object.defineProperty(card, 'offsetHeight', { value: 20 })
    Object.defineProperty(card, 'matches', { configurable: true, value: (selector: string) => selector === ':hover' })
    holdHeight(card, 10)
    expect(card.style.minHeight).toBe('')
    holdHeight(card, 48)
    expect(card.style.minHeight).toBe('48px')
    card.dispatchEvent(new Event('pointerleave'))
    expect(card.style.minHeight).toBe('')
    letGo(card)
    Object.defineProperty(card, 'matches', { configurable: true, value: () => false })
    holdHeight(card, 80)
    expect(card.style.minHeight).toBe('')
  })
})
