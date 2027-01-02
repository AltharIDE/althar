import { describe, expect, it } from 'vitest'

import { endedBy, overdrawnIn, panicsIn } from '../../e2e/driver/broke'
import { contentOf, inReadingOrder, isNot, type Line, resolve, saidOf, type Tree, UNSAID_NOW } from '../../e2e/driver/nativeTree'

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
    // And one behind the edge of the list that scrolls it, though inside the window.
    const clip = { x: 0, y: 90, width: 400, height: 400 }
    const behind = { ...tree, texts: [{ ...line('It has no retry', 20, 60, 200), visible: false, clip }] }
    const step = { by: 'text', text: 'It has no retry', options: {} } as const
    expect(resolve(behind, [step, { by: 'filter', visible: true }])).toHaveLength(1)
  })

  it('has a sentence whole, though the list’s edge falls between two of its lines', () => {
    const clip = { x: 0, y: 90, width: 400, height: 400 }
    const at = (text: string, y: number, visible: boolean) => ({ ...line(text, 20, y, 200), visible, clip })
    const lines = [at('saw files: a PDF', 60, false), at('about refunds', 80, true)]
    const tree: Tree = {
      width: 800,
      height: 600,
      scale: 1,
      appearance: 'light',
      reducedMotion: false,
      elements: [],
      texts: lines,
    }
    const step = { by: 'text', text: 'a PDF about refunds', options: {} } as const
    expect(resolve(tree, [step])).toHaveLength(1)
    // Words kept for a screen reader alone are seen through nothing: no line of what stands above them.
    const kept = { ...lines[0]!, clip: { x: 20, y: 60, width: 0, height: 0 } }
    expect(resolve({ ...tree, texts: [kept, lines[1]!] }, [step])).toHaveLength(0)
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

describe('what an assertion with `not` takes as shown', () => {
  it('is that the one part reads otherwise', () => {
    expect(isNot('false', 'true')).toBe(true)
    expect(isNot('true', 'true')).toBe(false)
    expect(isNot('Say more', /more$/)).toBe(false)
    expect(isNot('absent', 'visible')).toBe(true)
  })

  it('is nothing of a part that isn’t there, of several, or of one that doesn’t say', () => {
    for (const says of ['(0 parts)', '(2 parts)', '3 parts', UNSAID_NOW]) expect(isNot(says, 'visible'), says).toBe(false)
  })
})

describe('a heading of a level', () => {
  const heading = (label: string, level?: number) => ({
    path: [label],
    role: 'heading',
    label,
    value: null,
    description: null,
    placeholder: null,
    bounds: { x: 0, y: 0, width: 100, height: 20 },
    visible: true,
    ...(level === undefined ? {} : { level }),
  })

  it('is one that says it, not one that says none', () => {
    const tree: Tree = {
      width: 400,
      height: 300,
      scale: 1,
      appearance: 'light',
      reducedMotion: false,
      texts: [],
      elements: [heading('Computers', 1), heading('Mina’s Mac', 2), heading('Unsaid')],
    }
    const names = (level?: number) =>
      resolve(tree, [{ by: 'role', role: 'heading', options: level === undefined ? {} : { level } }]).map((found) =>
        'element' in found ? found.element.label : '',
      )
    expect(names(1)).toEqual(['Computers'])
    expect(names(2)).toEqual(['Mina’s Mac'])
    expect(names()).toHaveLength(3)
  })
})

describe('that the native app broke', () => {
  it('is each panic it wrote down, with why', () => {
    const written = [
      'level=info message="Althar started"',
      "thread 'main' (7366) panicked at crates/kit/src/a.rs:4:2:",
      'index out of bounds',
      'note: run with `RUST_BACKTRACE=1`',
      "thread '<unnamed>' panicked at crates/store/src/b.rs:1:1:",
      'the store went away',
    ].join('\n')
    expect(panicsIn(written)).toEqual([
      "thread 'main' (7366) panicked at crates/kit/src/a.rs:4:2:\nindex out of bounds",
      "thread '<unnamed>' panicked at crates/store/src/b.rs:1:1:\nthe store went away",
    ])
    expect(panicsIn('level=info message="Althar started"')).toEqual([])
  })

  it('is who has it draw every frame five times over', () => {
    const said = 'a frame drawn five times is asked for again at crates/kit/src/a.rs:4:2'
    expect(overdrawnIn(`Althar started\r\n${said}\n`)).toEqual([said])
    expect(overdrawnIn('Althar started')).toEqual([])
  })

  it('is that a fault ended it, and no quit or signal it was sent', () => {
    expect(endedBy({ exitCode: null, signalCode: 'SIGSEGV' })).toEqual(['It ended by SIGSEGV'])
    expect(endedBy({ exitCode: 101, signalCode: null })).toEqual(['It ended with 101'])
    expect(endedBy({ exitCode: 0xc0000005, signalCode: null })).toHaveLength(1)
    for (const quit of [
      { exitCode: 0, signalCode: null },
      { exitCode: null, signalCode: 'SIGTERM' },
      { exitCode: null, signalCode: null },
    ])
      expect(endedBy(quit)).toEqual([])
  })
})
