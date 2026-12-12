import { afterEach, describe, expect, it, vi } from 'vitest'

import { leaveBehind } from '../../../src/lib/motion/leaveBehind'
import { MOTION } from '../../../src/lib/motion/motion'

const settle = () => new Promise<void>((done) => queueMicrotask(done))

/** An animation that ends when the test says. */
function animating() {
  let end = () => {}
  const finished = new Promise<void>((done) => {
    end = done
  })
  const animate = vi.fn(() => ({ finished }) as unknown as Animation)
  Object.defineProperty(HTMLElement.prototype, 'animate', { value: animate, configurable: true, writable: true })
  return { animate, end: async () => (end(), await finished, await settle()) }
}

function dialog() {
  const box = document.createElement('div')
  box.id = 'box'
  box.setAttribute('role', 'dialog')
  box.innerHTML = '<label for="name">Name</label><input id="name" value="" /><textarea></textarea>'
  document.body.append(box)
  return box
}

afterEach(() => {
  document.body.replaceChildren()
  Reflect.deleteProperty(HTMLElement.prototype, 'animate')
})

describe('leaveBehind', () => {
  it('leaves an inert, hidden copy where it was, with what was typed, and takes it away once it has gone', async () => {
    const motion = animating()
    const box = dialog()
    box.querySelector('input')!.value = 'Typed'
    box.querySelector('textarea')!.value = 'More'
    const frames = [{ opacity: 1 }, { opacity: 0 }]
    leaveBehind(box, frames)
    box.remove()
    await settle()

    const copy = document.body.firstElementChild as HTMLElement
    expect(copy).not.toBe(box)
    expect(copy.getAttribute('aria-hidden')).toBe('true')
    expect(copy.inert).toBe(true)
    expect(copy.hasAttribute('role')).toBe(false)
    expect(copy.querySelector('[id]')).toBeNull()
    expect(copy.id).toBe('')
    expect(copy.style.pointerEvents).toBe('none')
    expect(copy.style.animation).toContain('none')
    expect(copy.querySelector('input')!.value).toBe('Typed')
    expect(copy.querySelector('textarea')!.value).toBe('More')
    expect(motion.animate).toHaveBeenCalledWith(frames, { ...MOTION.exit, fill: 'forwards' })

    await motion.end()
    expect(document.body.children).toHaveLength(0)
  })

  it('leaves nothing where the element is still on the page, as when an effect is only tried again', async () => {
    const motion = animating()
    const box = dialog()
    leaveBehind(box, [{ opacity: 0 }])
    await settle()
    expect(document.body.children).toHaveLength(1)
    expect(motion.animate).not.toHaveBeenCalled()
  })

  it('does nothing where there is no element, or no animating', async () => {
    const box = dialog()
    leaveBehind(null, [{ opacity: 0 }])
    leaveBehind(box, [{ opacity: 0 }])
    box.remove()
    await settle()
    expect(document.body.children).toHaveLength(0)
  })
})
