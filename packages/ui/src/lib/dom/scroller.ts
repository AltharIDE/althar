/** The nearest box around `from` that scrolls up and down: one that could, and has more than it shows. */
export const scrollerOf = (from: Node): HTMLElement | null => {
  for (let box = from.parentElement; box !== null; box = box.parentElement) {
    const { overflowY } = getComputedStyle(box)
    if ((overflowY === 'auto' || overflowY === 'scroll') && box.scrollHeight > box.clientHeight) return box
  }
  return null
}
