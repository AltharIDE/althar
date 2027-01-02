import { type RefObject, useEffect } from 'react'

import { travellingAt } from '../../lib/motion/ListMotion'
import s from './Board.module.css'

const within = (r: DOMRect, x: number, y: number) => x >= r.left && x <= r.right && y >= r.top && y <= r.bottom

/** A card's title, whose press is the card's (CardTitle.tsx): null where it opens nothing. */
const titleOf = (item: Element | null) => item?.querySelector<HTMLElement>(`.${s.open}`) ?? null

/**
 * Opens the card a press began on, though the card sets off for another lane while the button is down. It is drawn there
 * as another element, or slides from under the pointer, and a browser gives such a press to neither: a person who
 * pressed a card just as its task started got nothing. A card on its way is pressed where it shows too, as its copy
 * hears nothing. Where the card stood as it was pressed is where the button may come up. On one that stays, the press is the
 * browser's: let go on a button of its own, it opens nothing.
 */
export const useHeldPress = (board: RefObject<HTMLElement | null>) => {
  useEffect(() => {
    const root = board.current
    if (root === null) return
    let held: { readonly key: string; readonly item: Element; readonly title: HTMLElement; readonly at: DOMRect } | null = null
    const down = (event: PointerEvent) => {
      held = null
      // With Control held, a Mac's asks for a menu; elsewhere the browser's click will do.
      if (event.button !== 0 || event.ctrlKey || !event.isPrimary || !(event.target instanceof Element)) return
      const { clientX: x, clientY: y, target } = event
      const pressed = target.closest(`.${s.open}`)
      const going = root.contains(target) && pressed === null ? travellingAt(root, x, y) : null
      const item = going?.el ?? pressed?.closest<HTMLElement>('[data-move]') ?? null
      const title = titleOf(item)
      const key = item?.dataset.move
      if (item === null || title === null || key === undefined || !root.contains(item)) return
      held = { key, item, title, at: going?.shown ?? item.getBoundingClientRect() }
    }
    const heard = (event: MouseEvent) => {
      if (event.target instanceof Node && held?.title.contains(event.target)) held = null
    }
    const up = (event: PointerEvent) => {
      const was = held
      if (was === null || event.button !== 0 || !within(was.at, event.clientX, event.clientY)) return
      if (event.target instanceof Node && was.item.contains(event.target) && !was.title.contains(event.target)) {
        held = null
        return
      }
      // Its click, where it has one, comes right after.
      setTimeout(() => {
        if (held !== was) return
        held = null
        titleOf(root.querySelector(`[data-move="${CSS.escape(was.key)}"]`))?.click()
      })
    }
    const cancel = () => {
      held = null
    }
    document.addEventListener('pointerdown', down, true)
    document.addEventListener('click', heard, true)
    document.addEventListener('pointerup', up, true)
    document.addEventListener('pointercancel', cancel, true)
    document.addEventListener('dragstart', cancel, true)
    return () => {
      document.removeEventListener('pointerdown', down, true)
      document.removeEventListener('click', heard, true)
      document.removeEventListener('pointerup', up, true)
      document.removeEventListener('pointercancel', cancel, true)
      document.removeEventListener('dragstart', cancel, true)
    }
  }, [board])
}
