import { afterEach, describe, expect, it, vi } from 'vitest'

import { morphPairs, piecesIn, settle } from '../../../src/screens/WorkspaceWelcome/morph'

const pace = { length: 400, easing: 'ease-out', out: 160, inAt: 120, inFor: 250 }

afterEach(() => {
  vi.restoreAllMocks()
  document.body.replaceChildren()
})

const page = (html: string) => {
  const root = document.createElement('section')
  root.dataset.morphRoot = ''
  root.innerHTML = html
  document.body.append(root)
  return root
}

const place = (el: HTMLElement, box: DOMRect) => vi.spyOn(el, 'getBoundingClientRect').mockReturnValue(box)

describe('the welcome’s page transition', () => {
  it('keeps a copy of each title out of the accessibility tree and joins its center to its destination', () => {
    const old = page('<header id="old"><h1 id="old-title" data-morph="title" style="font-size: 20px">Welcome</h1></header>')
    const next = page('<h1 data-morph="title" data-morph-at="center" style="font-size: 30px">Welcome to Kestrel</h1>')
    const holder = document.createElement('div')
    const oldTitle = old.querySelector('h1')!
    const newTitle = next.querySelector('h1')!
    const oldBox = new DOMRect(20, 30, 120, 20)
    const newBox = new DOMRect(200, 150, 180, 30)
    place(oldTitle, oldBox)
    place(newTitle, newBox)
    const range = document.createRange()
    const bounds = vi
      .fn()
      .mockReturnValueOnce(new DOMRect(30, 30, 80, 20))
      .mockReturnValueOnce(new DOMRect())
    Object.defineProperty(range, 'getBoundingClientRect', { value: bounds })
    vi.spyOn(document, 'createRange').mockReturnValue(range)
    const animate = vi.fn(() => ({}) as Animation)
    Object.defineProperty(HTMLElement.prototype, 'animate', { configurable: true, value: animate, writable: true })
    try {
      const [a] = piecesIn(old)
      const [b] = piecesIn(next)
      expect(a).toMatchObject({ key: 'title', font: 20, ink: new DOMRect(30, 30, 80, 20), center: false, surface: false })
      expect(b).toMatchObject({ key: 'title', font: 30, ink: newBox, center: true, surface: false })
      const { laid, hidden, moves } = morphPairs([{ a: a!, b: b! }], holder, new DOMRect(10, 10), 'ghost', pace)
      expect(laid).toHaveLength(2)
      expect(moves).toHaveLength(2)
      expect(hidden).toEqual([newTitle])
      expect(newTitle.style.visibility).toBe('hidden')
      expect(laid[0]).toHaveAttribute('aria-hidden', 'true')
      expect(laid[0]?.inert).toBe(true)
      expect(laid[0]?.querySelector('[id]')).toBeNull()
      expect(laid[0]?.style.left).toBe('10px')
      expect(animate).toHaveBeenNthCalledWith(1, [{ transform: 'none' }, { transform: 'translate(195px, 120px) scale(1.5, 1.5)' }], {
        duration: 400,
        easing: 'ease-out',
        fill: 'both',
      })
    } finally {
      Reflect.deleteProperty(HTMLElement.prototype, 'animate')
    }
  })

  it('reshapes a surface separately from its contents and settles only finite entrance animations', () => {
    const old = page('<div data-morph="card" data-morph-as="box"><span>Old contents</span></div>')
    const next = page('<div data-morph="card"><span>New contents</span></div>')
    const holder = document.createElement('div')
    const from = old.querySelector('div')!
    const to = next.querySelector('div')!
    const box = new DOMRect(10, 20, 100, 50)
    const end = new DOMRect(50, 100, 200, 150)
    const a = { key: 'card', el: from, box, ink: box, font: 16, center: false, surface: true }
    const b = { ...a, el: to, box: end, ink: end, surface: false }
    const animate = vi.fn(() => ({}) as Animation)
    Object.defineProperty(HTMLElement.prototype, 'animate', { configurable: true, value: animate, writable: true })
    try {
      const { laid, moves } = morphPairs([{ a, b }], holder, new DOMRect(), 'ghost', pace)
      expect(moves).toHaveLength(4)
      expect(laid.map((copy) => copy.textContent)).toEqual(['', '', 'Old contents', 'New contents'])
      expect(animate).toHaveBeenNthCalledWith(
        1,
        [{ transform: 'none' }, { transform: 'translate(40px, 80px) scale(2, 3)' }],
        expect.anything(),
      )
      expect(animate).toHaveBeenNthCalledWith(
        5,
        [{ transform: 'none' }, { transform: 'translate(40px, 80px) scale(2, 2)' }],
        expect.anything(),
      )
    } finally {
      Reflect.deleteProperty(HTMLElement.prototype, 'animate')
    }
    const finish = vi.fn()
    const loop = vi.fn()
    Object.defineProperty(next, 'getAnimations', {
      value: () => [
        { finish, effect: { getComputedTiming: () => ({ iterations: 1 }) } },
        { finish: loop, effect: { getComputedTiming: () => ({ iterations: Infinity }) } },
      ],
    })
    settle(next)
    expect(finish).toHaveBeenCalledOnce()
    expect(loop).not.toHaveBeenCalled()
  })
})
