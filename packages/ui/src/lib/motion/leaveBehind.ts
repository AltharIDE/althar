import { MOTION, type Timing } from './motion'

/*
 * What goes as its consumer takes it away, as a dialog does when it is
 * unmounted: a still copy of it, left where it was for as long as it takes to
 * go, then nothing. What was live goes at once; the copy is inert, hidden from
 * assistive technology, and lets the pointer through, so nothing waits on it.
 * Called as the element unmounts. Where it is still on the page a moment
 * later, it wasn't going (React's strict mode trying an effect again), and
 * nothing is left behind.
 */
export function leaveBehind(element: HTMLElement | null, frames: Keyframe[], timing: Timing = MOTION.exit): void {
  if (element === null || typeof element.animate !== 'function') return
  const copy = element.cloneNode(true) as HTMLElement
  const scrolled = element.scrollTop
  // A field shows what was typed in it, not what it started with.
  const fields = element.querySelectorAll<HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement>('input, textarea, select')
  const copies = copy.querySelectorAll<HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement>('input, textarea, select')
  fields.forEach((field, i) => {
    const same = copies[i]
    if (same !== undefined) same.value = field.value
  })
  queueMicrotask(() => {
    if (element.isConnected) return
    for (const named of [copy, ...copy.querySelectorAll('[id]')]) named.removeAttribute('id')
    copy.removeAttribute('role')
    copy.setAttribute('aria-hidden', 'true')
    copy.inert = true
    copy.style.animation = 'none'
    copy.style.pointerEvents = 'none'
    document.body.append(copy)
    copy.scrollTop = scrolled
    const gone = () => copy.remove()
    copy.animate(frames, { ...timing, fill: 'forwards' }).finished.then(gone, gone)
  })
}
