import { expect } from 'storybook/test'

/** A word with nowhere to break, longer than any card is wide: a path, a branch or a link as people and agents write them. */
export const LONG_WORD = 'RefundsForPartnersWhoNeverPickUpThePhone'.repeat(5)

/** Nothing the part draws runs out of it, or has it scroll sideways. */
export async function keepsIn(part: Element) {
  await expect(part.scrollWidth).toBeLessThanOrEqual(part.clientWidth)
}
