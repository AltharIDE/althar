/*
 * What a terminal is given to draw, kept to what a program means. Two things a few bytes of output ask for would hold the
 * window for as long as they liked, whether a program is broken, a file isn't text or somebody means it: a letter repeated
 * (REP, `CSI n b`), which xterm.js writes out n times, two thousand million where it is asked to; and marks over one letter
 * without end, which it copies whole for each. The native app keeps to the same (terminal/src/emulator.rs).
 */

/** What a control does within a sequence it does at once, and the sequence goes on. */
const WITHIN = '\\0-\\x17\\x19\\x1c-\\x1f\\x7f'
const BEGINS = `(?:\\x1b[${WITHIN}]*\\[|\\x9b)`
const REPEAT = new RegExp(`${BEGINS}([${WITHIN}0-;]*)b`, 'g')
/** A sequence the output ends within, which may be a repeat once the rest of it comes. */
const BEGUN = new RegExp(`(?:\\x1b[${WITHIN}]*|${BEGINS}[${WITHIN}0-;]*)$`)
const NOT_CONTROLS = new RegExp(`[^${WITHIN}]`, 'g')
/** A sequence longer than any a program means is thrown away. */
const LONGEST = 1_024
/** As many marks as a letter of any script has. */
const MARKS = /(\p{Mn}{16})\p{Mn}+/gu

/** Gives each piece of output on, a letter repeated to a row at most, as tmux has it, and a letter's marks to a few. */
export const bounded = () => {
  let begun = ''
  return (printed: string, columns: number): string => {
    let whole = begun + printed
    begun = ''
    if (whole.includes('\x1b') || whole.includes('\x9b')) {
      whole = whole.replace(REPEAT, (sequence, said: string) => {
        const asks = Number(said.replace(/[^\d:;]/g, '').split(/[:;]/, 1)[0])
        // The controls within it, then the repeat.
        return asks > columns ? `${said.replace(NOT_CONTROLS, '')}\x1b[${columns}b` : sequence
      })
      const tail = BEGUN.exec(whole)?.[0] ?? ''
      whole = whole.slice(0, whole.length - tail.length)
      if (tail.length <= LONGEST) begun = tail
    }
    return whole.replace(MARKS, '$1')
  }
}
