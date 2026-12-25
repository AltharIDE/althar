import type { Plugin } from 'vite-plus'

/*
 * V8 keeps a script's text in the heap of each process that loads it, a byte a
 * character while every character is Latin-1 and two once one isn't. One ’, …
 * or › anywhere in a chunk doubles the whole of it, in main, the runtime and
 * every page alike. So the builds write their chunks in ASCII (`charset`), and
 * this fails a build where a chunk still has a character past Latin-1: one the
 * bundler can't escape, as in a template literal's text, or in a comment it
 * keeps.
 */

/** A character past Latin-1, with its line and what the line says. */
export interface PastLatin1 {
  readonly line: number
  readonly text: string
  readonly character: string
}

/** Each character past Latin-1 in `code`, up to `most`: none where V8 keeps it a byte a character. */
export const pastLatin1 = (code: string, most = 10): ReadonlyArray<PastLatin1> => {
  const found: Array<PastLatin1> = []
  let line = 1
  for (let at = 0; at < code.length && found.length < most; at++) {
    const unit = code.charCodeAt(at)
    if (unit === 10) line++
    if (unit <= 0xff) continue
    const end = code.indexOf('\n', at)
    const whole = code.slice(code.lastIndexOf('\n', at) + 1, end === -1 ? undefined : end)
    const character = String.fromCodePoint(code.codePointAt(at) ?? unit)
    found.push({ line, text: whole.trim().slice(0, 160), character })
    at += character.length - 1
  }
  return found
}

/** Fails the build where a chunk would cost V8 two bytes a character, naming the chunk and each line and character. */
export const oneByte = (): Plugin => ({
  name: 'althar:one-byte',
  generateBundle(_options, bundle) {
    const said = Object.values(bundle).flatMap((file) =>
      file.type === 'chunk'
        ? pastLatin1(file.code).map(({ line, text, character }) => `${file.fileName}:${line}: ${character} in ${text}`)
        : [],
    )
    if (said.length > 0)
      this.error(
        `A chunk has a character past Latin-1, so V8 would keep all of it at two bytes a character. Write it as an escape, or ` +
          `pass it in as a value where the bundler can't escape it, as in a template literal's text:\n${said.join('\n')}`,
      )
  },
})
