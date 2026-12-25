/*
 * What a terminal is given to draw, kept to what a program means. A few bytes of output can ask for what would hold the
 * window for as long as they liked, whether a program is broken, a file isn't text or somebody means it. Asked for two
 * thousand million of something, xterm.js does it that many times: a letter repeated (REP, `CSI n b`), lines put in or taken
 * out (`L`, `M`), the screen scrolled (`S`, `T`), tabs gone on or back by (`I`, `Z`). Each is asked for as often as there is
 * room for, which looks the same. Marks over one letter without end it copies whole for each, so a letter has a few. The
 * native app keeps to the same (terminal/src/emulator.rs).
 */

/** What a control does within a sequence it does at once, and the sequence goes on. */
const WITHIN = '\\0-\\x17\\x19\\x1c-\\x1f\\x7f'
const BEGINS = `(?:\\x1b[${WITHIN}]*\\[|\\x9b)`
const COUNTED = new RegExp(`${BEGINS}([${WITHIN}0-;]*)([bILMSTZ])`, 'g')
/** Those that go along a row; the rest go down the screen. */
const ALONG = 'bIZ'
/** A sequence the output ends within, which may be a counted one once the rest of it comes. */
const BEGUN = new RegExp(`(?:\\x1b[${WITHIN}]*|${BEGINS}[${WITHIN}0-;]*)$`)
const NOT_CONTROLS = new RegExp(`[^${WITHIN}]`, 'g')
/** A sequence longer than any a program means is thrown away. */
const LONGEST = 1_024
/** As many marks as a letter of any script has. */
const MARKS = /(\p{Mn}{16})\p{Mn}+/gu

/** The longest title, link or list of colours a program means. */
export const LONGEST_STRING = 4_096
/** Those xterm.js reads whole however long they are: titles, colours set and put back, links. */
export const STRINGS = [0, 1, 2, 4, 8, 104] as const

/** How much is given at once: xterm.js lets the window draw and answer between one piece and the next, never within one. */
const PIECE = 4_096
export const pieces = (printed: string): ReadonlyArray<string> =>
  printed.length <= PIECE
    ? [printed]
    : Array.from({ length: Math.ceil(printed.length / PIECE) }, (_, at) => printed.slice(at * PIECE, (at + 1) * PIECE))

/** Gives each piece of output on, what it counts kept to a row or the screen, as tmux has it, and a letter's marks to a few. */
export const bounded = () => {
  let begun = ''
  return (printed: string, columns: number, rows: number): string => {
    let whole = begun + printed
    begun = ''
    if (whole.includes('\x1b') || whole.includes('\x9b')) {
      whole = whole.replace(COUNTED, (sequence, said: string, does: string) => {
        const asks = Number(said.replace(/[^\d:;]/g, '').split(/[:;]/, 1)[0])
        const most = ALONG.includes(does) ? columns : rows
        // The controls within it, then what it asks.
        return asks > most ? `${said.replace(NOT_CONTROLS, '')}\x1b[${most}${does}` : sequence
      })
      const tail = BEGUN.exec(whole)?.[0] ?? ''
      whole = whole.slice(0, whole.length - tail.length)
      if (tail.length <= LONGEST) begun = tail
    }
    return whole.replace(MARKS, '$1')
  }
}
