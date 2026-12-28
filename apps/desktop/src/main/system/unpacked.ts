import { spawn } from 'node:child_process'
import { existsSync, readFileSync, readlinkSync, realpathSync } from 'node:fs'

/*
 * Althar's AppImage on a Linux with no FUSE to mount it, which unpacks it to run it (`APPIMAGE_EXTRACT_AND_RUN`): in a folder named
 * by what is in it, so every start of the same one shares it, and removed as any of them ends. A second start, as a link to
 * Althar is, only hands itself to the one that is open, and took every file away from under it.
 */

/** What a process runs, and which started it. */
type About = (pid: number) => { readonly program: string; readonly parent: number } | undefined

const about: About = (pid) => {
  try {
    const parent = /^PPid:\s*(\d+)$/m.exec(readFileSync(`/proc/${pid}/status`, 'utf8'))?.[1]
    return parent === undefined ? undefined : { program: readlinkSync(`/proc/${pid}/exe`), parent: Number(parent) }
  } catch {
    return undefined
  }
}

/** The process that unpacked this one and waits for its end to clear up: among those that started it, the one that runs the AppImage itself. */
export const unpackerOf = (image: string, start: number, says: About = about): number | undefined => {
  let pid = start
  // The AppImage's own script may stand between.
  for (let up = 0; up < 4; up++) {
    const found = says(pid)
    if (found === undefined) return undefined
    if (found.program === image) return pid
    pid = found.parent
  }
  return undefined
}

/** The folder an AppImage was unpacked in, of a program in one. */
export const unpackedIn = (program: string): string | undefined => /^.*?\/appimage_extracted_[^/]*(?=\/)/.exec(program)?.[0]

/**
 * A start that waited for the Althar quitting to go is left without its files, which went with that one: once they have gone it
 * has the AppImage unpack them again and start in its place. Whether it did.
 */
export const startsOver = (program = process.execPath, image = process.env.APPIMAGE, args = process.argv.slice(1)): boolean => {
  const folder = process.platform === 'linux' && image !== undefined ? unpackedIn(program) : undefined
  if (folder === undefined || image === undefined) return false
  // They go a moment after it does; ones that stay are another start's, and this one's.
  for (let waited = 0; waited < 5_000 && existsSync(folder); waited += 50) Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 50)
  if (existsSync(folder)) return false
  spawn(image, args, { detached: true, stdio: 'ignore' }).unref()
  return true
}

/** Leaves the folder to the Althar that is open: what would clear it up as this start ends is ended first. */
export const leavesTheFiles = (): void => {
  const image = process.env.APPIMAGE
  if (process.platform !== 'linux' || image === undefined || unpackedIn(process.execPath) === undefined) return
  try {
    const unpacker = unpackerOf(realpathSync(image), process.ppid)
    if (unpacker !== undefined) process.kill(unpacker, 'SIGKILL')
  } catch {
    // Gone already, or not to be found: it does what it does.
  }
}
