import { expect, test } from 'bun:test'

import type { Element, Line, Tree } from '../../../desktop/e2e/driver/nativeTree'
import { chanceOf, chosen, onlyLater, partsOf, shortest, whereStale, wrongIn } from './steps'

const part = (role: string, label: string, more: Partial<Element> = {}): Element => ({
  path: [label],
  role,
  label,
  value: null,
  description: null,
  placeholder: null,
  bounds: { x: 10, y: 10, width: 80, height: 20 },
  visible: true,
  ...more,
})
const line = (text: string, x: number, width: number, more: Partial<Line> = {}): Line => ({
  text,
  bounds: { x, y: 0, width, height: 16 },
  visible: true,
  at: 0,
  ...more,
})
const tree = (elements: ReadonlyArray<Element>, texts: ReadonlyArray<Line> = []): Tree => ({
  width: 800,
  height: 600,
  scale: 1,
  appearance: 'light',
  reducedMotion: false,
  elements,
  texts,
})
const named = (_: Tree, element: Element) => element.label ?? ''

test('the same seed takes the same steps', () => {
  const parts = partsOf(tree([part('button', 'Send'), part('textinput', 'Name'), part('tab', 'Board')]), named)
  const walk = (seed: number) => {
    const chance = chanceOf(seed)
    return Array.from({ length: 50 }, () => chosen(parts, chance))
  }
  expect(walk(7)).toEqual(walk(7))
  expect(walk(7)).not.toEqual(walk(8))
})

test('presses only what is shown and enabled, and never what reaches outside', () => {
  const parts = partsOf(
    tree([
      part('button', 'Send'),
      part('button', 'Send', { path: ['second'] }),
      part('button', 'Gone', { visible: false }),
      part('button', 'Behind', { under: true }),
      part('button', 'Off', { disabled: true }),
      part('button', 'Open in browser'),
      part('menuitem', 'Quit Althar'),
      part('heading', 'Tasks'),
      part('button', 'Clipped', { clip: { x: 0, y: 200, width: 100, height: 100 } }),
    ]),
    named,
  )
  expect(parts.map(({ name, nth }) => [name, nth])).toEqual([
    ['Send', 0],
    ['Send', 1],
  ])
})

test('says what is wrong with a window as it stands', () => {
  expect(
    wrongIn(
      tree([part('textinput', 'Find', { focused: true, path: ['a', 'b'] }), part('combobox', 'Find', { focused: true, path: ['a'] })]),
    ),
  ).toEqual([])
  expect(wrongIn(tree([part('button', 'One', { focused: true }), part('button', 'Two', { focused: true })]))).toHaveLength(1)
  expect(wrongIn(tree([part('menu', 'More', { from: 3, to: 3 })]))).toHaveLength(1)
  expect(wrongIn(tree([part('menu', 'More', { from: 0, to: 1 })], [line('Rename', 10, 40)]))).toEqual([])
  expect(wrongIn(tree([], [line('A long title', 700, 200)]))).toHaveLength(1)
  // Cut by what it is seen through, which ends inside the window.
  expect(wrongIn(tree([], [line('A long title', 500, 400, { clip: { x: 400, y: 0, width: 300, height: 100 } })]))).toEqual([])
})

test('cuts a walk down to the steps that matter', async () => {
  let tried = 0
  const walk = Array.from({ length: 100 }, (_, at) => at)
  const fails = async (some: ReadonlyArray<number>) => {
    tried += 1
    return some.includes(13) && some.includes(80)
  }
  expect(await shortest(walk, fails)).toEqual([13, 80])
  expect(tried).toBeLessThan(100)
  expect(await shortest(walk, fails, () => true)).toEqual(walk)
})

test('says what stands where something was drawn stale', () => {
  const box = (x: number) => `bounds: Bounds { origin: Point { x: ${x}px (scaled), y: 12px (scaled) }, size: Size { 5px (scaled) } }`
  const window = tree([part('button', 'Send')], [line('Send it', 200, 60)])
  expect(whereStale(`glyph 1 of 2 is Some("${box(20)}"), and drawn whole, of 2, Some("${box(210)}")`, window, window)).toBe(
    'it was at 21, 13: button "Send"; whole at 211, 13: "Send it"',
  )
})

test('lets pass what is stale only of a clock that turned', () => {
  expect(onlyLater('it was at 5, 7: button "Plan, 1m ago"; whole at 5, 7: button "Plan, 2m ago"')).toBe(true)
  expect(onlyLater('it was at 5, 7: button "Plan, 2m ago"; whole at 5, 8: button "Plan, 2m ago"')).toBe(false)
  expect(onlyLater('it was at 5, 7: button "Latest"; whole at 9, 9: "Reply"')).toBe(false)
})
