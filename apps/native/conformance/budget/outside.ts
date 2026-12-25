/*
 * What feel.ts and answers.ts see of an app from outside it, on an X display: seen.c, built and asked for one act at a time.
 */

import { execFileSync, spawn } from 'node:child_process'
import { join } from 'node:path'

import type { Seen } from './inside'

/** The watcher, built each time in `out`: a second's work. Its libraries' headers are often not there, their files are. */
export const built = (out: string) => {
  const at = join(out, 'seen')
  execFileSync('cc', ['-O2', '-w', '-o', at, join(import.meta.dir, 'seen.c'), '-lX11', '-lXext', '-l:libXtst.so.6'])
  return at
}

/** The window on the display of a size, brought to its corner and given the keys. */
export const windowOf = async (app: string, width: number, height: number) => {
  const id = execFileSync('xdotool', ['search', '--onlyvisible', '--name', '.'], { encoding: 'utf8' })
    .trim()
    .split('\n')
    .find((one) => execFileSync('xdotool', ['getwindowgeometry', one], { encoding: 'utf8' }).includes(`${width}x${height}`))
  if (id === undefined) throw new Error(`${app}’s window isn’t on the display at ${width}x${height}`)
  execFileSync('xdotool', ['windowmove', id, '0', '0', 'windowfocus', id])
  await Bun.sleep(500)
  return id
}

export interface Watcher {
  /** Does one of seen.c's acts, and says what was seen of it. */
  readonly act: (what: string) => Promise<Seen>
  readonly stop: () => void
}

/** Watches the first `width` by `height` pixels of the display, where the window `id` is. */
export const watched = (seenAt: string, id: string, width: number, height: number): Watcher => {
  const child = spawn(seenAt, ['0', '0', String(width), String(height)], { stdio: ['pipe', 'pipe', 'inherit'] })
  child.setMaxListeners(0)
  let heard = ''
  let answer: ((seen: Seen) => void) | undefined
  child.stdout.on('data', (chunk) => {
    heard += String(chunk)
    const end = heard.indexOf('\n')
    if (end === -1) return
    const line = heard.slice(0, end)
    heard = heard.slice(end + 1)
    answer?.(JSON.parse(line) as Seen)
  })
  return {
    act: (what) =>
      new Promise<Seen>((done, refused) => {
        answer = done
        child.once('exit', () => refused(new Error(`seen ended at ${what}`)))
        child.stdin.write(`${what.replace('WINDOW', id)}\n`)
      }),
    stop: () => void child.kill(),
  }
}
