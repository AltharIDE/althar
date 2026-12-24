/**
 * Tells the browser's own move up from a reader's, for what follows a scroller's end. As a scroller's contents get shorter, or
 * its room taller, the browser moves a view at the end up, to the new end. Its scroll is heard a frame later, and by then more
 * may have come, or a composer grown under it have taken the room again: the view is well above the end, moved up, and nobody
 * scrolled. But it stands to the pixel where the end was, for contents or a room the scroller had, which a reader's hardly ever does.
 */
export const endsSeen = () => {
  let contents = 0
  let room = 0
  /** The most room it had: with nothing in a composer under it, as when what was in it is sent. */
  let most = 0
  return {
    /** Takes what the scroller's contents and room are now, once whatever follows its end has acted on them. */
    see: (el: HTMLElement) => {
      contents = el.scrollHeight
      room = el.clientHeight
      most = Math.max(most, room)
    },
    /**
     * Whether a view that moved up stands where an end was: the browser moved it. Not at the very top, where the end is of
     * whatever fits the room: a reader goes there by one key.
     */
    isAt: (el: HTMLElement): boolean =>
      el.scrollTop > 0 &&
      [el.scrollHeight, contents].some((tall) =>
        [el.clientHeight, room, most].some((high) => high > 0 && Math.abs(tall - high - el.scrollTop) <= 1),
      ),
  }
}
