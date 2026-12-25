import { describe, expect, it } from 'vitest'

import { bounded, pieces } from '../../../src/chrome/TerminalView/bounded'

/* What a terminal is given: a letter repeated to a row at most, however it is asked, and everything else as it came. */

const ESC = '\x1b'
const given = (...pieces: Array<string>) => {
  const keep = bounded()
  return pieces.map((piece) => keep(piece, 80, 24)).join('')
}

describe('a letter repeated', () => {
  it('goes to a row at most, however it is asked and wherever the output is cut', () => {
    for (const asks of [`${ESC}[2147483647b`, `${ESC}[65535;1b`, `${ESC}[00000065535b`, '\x9b65535b']) {
      expect(given(`x${asks}y`)).toBe(`x${ESC}[80by`)
      for (let at = 1; at < asks.length; at++) expect(given(`x${asks.slice(0, at)}`, `${asks.slice(at)}y`)).toBe(`x${ESC}[80by`)
    }
    // What a control within it does is done.
    expect(given(`x${ESC}[655\x0735b`)).toBe(`x\x07${ESC}[80b`)
  })

  it('is as it was where a row holds it, with every other sequence', () => {
    for (const text of [
      `x${ESC}[4b`,
      `${ESC}[31mred${ESC}[0m bold`,
      `${ESC}]0;a tab${ESC}\\b`,
      `${ESC}[?2004h${ESC}[1;3Hb`,
      `${ESC}[38;2;255;0;0;48;2;0;0;255mb`,
    ])
      for (let at = 0; at <= text.length; at++) expect(given(text.slice(0, at), text.slice(at), '.')).toBe(`${text}.`)
  })

  it('is thrown away where its sequence never ends', () => {
    expect(given(`a${ESC}[${'9;'.repeat(4_000)}`, 'b')).toBe('ab')
  })
})

describe('what is asked for many times', () => {
  it('is done as often as there is room for: along the row, or down the screen', () => {
    for (const does of ['I', 'Z']) expect(given(`x${ESC}[2147483647${does}y`)).toBe(`x${ESC}[80${does}y`)
    for (const does of ['L', 'M', 'S', 'T']) {
      expect(given(`x${ESC}[2147483647${does}y`)).toBe(`x${ESC}[24${does}y`)
      expect(given(`x${ESC}[21474`, `83647${does}y`)).toBe(`x${ESC}[24${does}y`)
      expect(given(`x${ESC}[24${does}y`)).toBe(`x${ESC}[24${does}y`)
    }
  })
})

it('is given a piece at a time, all of it in order', () => {
  const printed = Array.from({ length: 3_000 }, (_, at) => `line ${at}\r\n`).join('')
  const given = pieces(printed)
  expect(Math.max(...given.map((piece) => piece.length))).toBeLessThanOrEqual(4_096)
  expect(given.join('')).toBe(printed)
  expect(pieces('')).toEqual([''])
})

it('gives a letter as many marks as any has, not a million', () => {
  expect(given(`e${'\u0301'.repeat(100_000)}x`)).toBe(`e${'\u0301'.repeat(16)}x`)
  expect(given('Ça a été 👩‍👩‍👧 กิ้')).toBe('Ça a été 👩‍👩‍👧 กิ้')
})
