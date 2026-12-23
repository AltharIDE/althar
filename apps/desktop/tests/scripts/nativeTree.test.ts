import { describe, expect, it } from 'vitest'

import { contentOf, coverOf, inReadingOrder, type Line, resolve, saidOf, type Tree } from '../../e2e/driver/nativeTree'

/*
 * What the specs' driver reads of the native window: its text comes line by line as it was painted, a sentence's own words
 * before what is set among them.
 */

const line = (text: string, x: number, y: number, width: number): Line => ({
  text,
  bounds: { x, y, width, height: 20 },
  visible: true,
})
const read = (lines: ReadonlyArray<Line>) => inReadingOrder(lines).map((one) => one.text)

describe('the order the native window’s text is read in', () => {
  it('puts what is set among a sentence’s words where it stands, on each of its rows', () => {
    const words = [line('A finished task pushes', 0, 0, 150), line(', named', 260, 0, 50), line('for its issue.', 0, 24, 90)]
    const picks = [line('its branch alone', 158, 1, 98), line('althar/login', 316, 1, 80)]
    expect(read([...words, ...picks])).toEqual(['A finished task pushes', 'its branch alone', ', named', 'althar/login', 'for its issue.'])
  })

  it('leaves columns as they were painted, one read to its foot before the next', () => {
    const lines = [line('Name', 0, 0, 40), line('Fix login', 0, 24, 70), line('When', 300, 0, 40), line('1m ago', 300, 24, 50)]
    expect(read(lines)).toEqual(['Name', 'Fix login', 'When', '1m ago'])
  })
})

describe('what is inside a part of the native window', () => {
  it('takes no line painted before the part, as a page’s under a dialog', () => {
    const window = { x: 0, y: 0, width: 400, height: 300 }
    const dialog = {
      path: ['dialog'],
      role: 'dialog',
      label: 'Pair a phone',
      value: null,
      description: null,
      placeholder: null,
      bounds: { x: 0, y: 0, width: 400, height: 200 },
      visible: true,
      from: 1,
    }
    const tree: Tree = {
      ...window,
      scale: 1,
      appearance: 'light',
      reducedMotion: false,
      elements: [dialog],
      texts: [
        { ...line('iPhone', 20, 40, 60), at: 0 },
        { ...line('iPhone', 40, 120, 60), at: 1 },
      ],
    }
    const found = resolve(tree, [
      { by: 'role', role: 'dialog', options: {} },
      { by: 'text', text: 'iPhone', options: { exact: true } },
    ])
    expect(found.map((one) => ('line' in one ? one.line.at : null))).toEqual([1])
  })

  it('takes the lines painted as the part was, scrolled out of its box or not, and no other out of it', () => {
    const window = { x: 0, y: 0, width: 400, height: 300 }
    const thread = {
      path: ['thread'],
      role: 'region',
      label: 'Conversation',
      value: null,
      description: null,
      placeholder: null,
      bounds: { x: 0, y: 100, width: 400, height: 200 },
      visible: true,
      from: 1,
      to: 3,
    }
    const tree: Tree = {
      ...window,
      scale: 1,
      appearance: 'light',
      reducedMotion: false,
      elements: [thread],
      texts: [
        { ...line('Explore the roles', 20, 10, 100), at: 0 },
        { ...line('Explore the roles', 20, -80, 100), visible: false, at: 1 },
        { ...line('Explore the roles', 20, 140, 100), at: 2 },
        { ...line('Explore the roles', 20, 40, 100), at: 3 },
      ],
    }
    const found = resolve(tree, [
      { by: 'role', role: 'region', options: {} },
      { by: 'text', text: 'Explore the roles', options: { exact: true } },
    ])
    expect(found.map((one) => ('line' in one ? one.line.at : null))).toEqual([1, 2])
  })
})

describe('what a conversation scrolled past', () => {
  it('is inside it still, where a part of it that scrolled out holds it', () => {
    const part = (path: ReadonlyArray<string>, role: string, y: number, height: number, visible: boolean) => ({
      path,
      role,
      label: role,
      value: null,
      description: null,
      placeholder: null,
      bounds: { x: 0, y, width: 400, height },
      visible,
    })
    const tree: Tree = {
      width: 800,
      height: 600,
      scale: 1,
      appearance: 'light',
      reducedMotion: false,
      elements: [
        part(['conversation'], 'region', 100, 400, true),
        part(['conversation', 'first'], 'article', -200, 60, false),
        part(['board', 'card'], 'article', -100, 60, false),
      ],
      texts: [
        { ...line('It has no retry', 20, -180, 200), visible: false },
        { ...line('It has no retry', 20, -80, 200), visible: false },
        line('It has no retry', 20, 300, 200),
      ],
    }
    const found = resolve(tree, [
      { by: 'role', role: 'region', options: {} },
      { by: 'text', text: 'It has no retry', options: {} },
    ])
    expect(found.map((one) => ('line' in one ? one.line.bounds.y : null))).toEqual([-180, 300])
    // Past the window's top it is still visible, as Playwright's own filter has it.
    const visible = resolve(tree, [
      { by: 'text', text: 'It has no retry', options: {} },
      { by: 'filter', visible: true },
    ])
    expect(visible).toHaveLength(3)
  })
})

describe('a line with a link set among its words', () => {
  it('is read with it, where it stands', () => {
    const words: Line = {
      ...line('Done: retries three times, then .', 0, 0, 300),
      runs: [
        { text: 'Done:', bounds: { x: 0, y: 0, width: 40, height: 20 } },
        { text: 'retries three times, then', bounds: { x: 100, y: 0, width: 150, height: 20 } },
        { text: '.', bounds: { x: 295, y: 0, width: 5, height: 20 } },
      ],
    }
    const texts = [words, line('retry.ts', 45, 1, 50), line('stops', 255, 1, 38), line('retry.ts', 45, 40, 50)]
    expect(saidOf({ texts }, words)).toBe('Done: retry.ts retries three times, then stops.')
  })
})

describe('a line with code among its words', () => {
  const code: Line = {
    ...line('Run npm test before you push.', 0, 0, 220),
    spans: [{ text: 'npm test', bounds: { x: 32, y: 0, width: 60, height: 20 } }],
  }
  const tree: Tree = { width: 400, height: 300, scale: 1, appearance: 'light', reducedMotion: false, elements: [], texts: [code] }
  const found = (text: string, exact: boolean) =>
    resolve(tree, [{ by: 'text', text, options: { exact } }]).map((one) => ('line' in one ? one.line.text : one.element.path))

  it('is found by the code alone, an element of its own on the web', () => {
    expect(found('npm test', true)).toEqual(['npm test'])
    expect(found('npm', false)).toEqual(['npm test'])
  })

  it('is found whole by words outside it', () => {
    expect(found('before you', false)).toEqual(['Run npm test before you push.'])
  })
})

describe('what a part that scrolls holds', () => {
  it('has what is scrolled away, in its order, though it lies behind the heading, and nothing painted after the part', () => {
    const texts = [
      line('npm run dev', 10, 10, 80),
      { ...line('line 1', 10, -30, 80), visible: false },
      { ...line('line 2', 10, 10, 80), visible: false },
      line('line 3', 10, 50, 80),
      line('elsewhere', 10, 500, 80),
    ].map((one, at) => ({ ...one, at }))
    const element = {
      path: ['console'],
      role: 'dialog',
      label: 'Output of npm run dev',
      value: null,
      description: null,
      placeholder: null,
      bounds: { x: 0, y: 0, width: 400, height: 200 },
      visible: true,
      from: 0,
      to: 4,
    }
    const tree: Tree = { width: 800, height: 600, scale: 1, appearance: 'light', reducedMotion: false, elements: [element], texts }
    expect(contentOf(tree, { element })).toBe('npm run dev line 1 line 2 line 3')
  })
})

describe('what floats over a part of the native window', () => {
  const part = (path: ReadonlyArray<string>, from: number, to: number, y: number, height: number, width = 400) => ({
    path,
    role: 'button',
    label: path.at(-1)!,
    value: null,
    description: null,
    placeholder: null,
    bounds: { x: 0, y, width, height },
    visible: true,
    from,
    to,
  })
  const open = part(['thread', 'card', 'open'], 3, 4, 500, 40)
  const at = { x: 200, y: 520 }
  const covered = (...others: ReadonlyArray<ReturnType<typeof part>>) => {
    const elements = [open, ...others]
    const tree: Tree = { width: 400, height: 600, scale: 1, appearance: 'light', reducedMotion: false, elements, texts: [] }
    return coverOf(tree, { element: open }, at)
  }

  it('is the button drawn over its middle, after it', () => {
    const latest = part(['face', 'latest'], 5, 6, 510, 30)
    expect(covered(latest)).toEqual(latest.bounds)
  })

  it('is nothing drawn before it, beside its middle, in it or round it', () => {
    expect(covered(part(['page'], 0, 1, 0, 600))).toBeUndefined()
    expect(covered(part(['face', 'latest'], 5, 6, 530, 30))).toBeUndefined()
    expect(covered(part(['thread', 'card', 'open', 'mark'], 4, 4, 510, 20))).toBeUndefined()
    expect(covered(part(['thread', 'card'], 4, 5, 480, 80))).toBeUndefined()
  })
})
