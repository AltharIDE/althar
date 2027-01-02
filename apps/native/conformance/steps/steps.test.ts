import { deepEqual, equal } from 'node:assert/strict'
import { test } from 'node:test'

import type { Picture } from '../compare/png'
import { changes, movedApart, paired } from './lines'
import { spotsApart } from './pictures'

/** A white window with dark boxes in it. */
const drawn = (...boxes: ReadonlyArray<readonly [x: number, y: number, width: number, height: number]>): Picture => {
  const [width, height] = [200, 160]
  const data = new Uint8Array(width * height * 4).fill(255)
  for (const [x, y, wide, high] of boxes)
    for (let row = y; row < y + high; row += 1)
      for (let column = x; column < x + wide; column += 1) data.fill(0, (row * width + column) * 4, (row * width + column) * 4 + 3)
  return { width, height, data }
}

test('what is a pixel along, or a little further down, is the same', () => {
  deepEqual(spotsApart(drawn([20, 20, 40, 10]), drawn([21, 20, 40, 10])), [])
  deepEqual(spotsApart(drawn([20, 60, 40, 10]), drawn([20, 84, 40, 10])), [])
})

test('what only one has is a spot, the largest first, and one left out isn’t looked at', () => {
  const [one, two] = [drawn([16, 16, 16, 16], [96, 96, 64, 32]), drawn()]
  const spots = spotsApart(one, two)
  deepEqual(
    spots.map(({ box }) => box),
    [
      { x: 96, y: 96, width: 64, height: 32 },
      { x: 16, y: 16, width: 16, height: 16 },
    ],
  )
  equal(spotsApart(one, two, [{ x: 0, y: 0, width: 200, height: 40 }]).length, 1)
})

test('steps are paired by what was done, past one that only one app has', () => {
  const by = (step: string) => step.slice(4)
  deepEqual(paired(['000-click', '001-key', '002-click'], ['000-click', '001-click', '002-key', '003-click'], by), [
    ['000-click', '000-click'],
    ['001-key', '002-key'],
    ['002-click', '003-click'],
  ])
})

test('the lines read otherwise stand side by side', () => {
  deepEqual(changes(['a', 'b', 'c', 'd'], ['a', 'x', 'c', 'd', 'e']), [
    ['b', 'x'],
    ['', 'e'],
  ])
})

test('a line read in another place is told from one that isn’t read', () => {
  deepEqual(movedApart(changes(['a', 'b', 'c'], ['b', 'x', 'a'])), { moved: ['a'], rest: [['c', 'x']] })
})
