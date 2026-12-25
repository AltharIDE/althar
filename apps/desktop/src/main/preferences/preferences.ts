import { mkdir, open, readFile, rename, unlink } from 'node:fs/promises'
import { join } from 'node:path'

import { type AppPreferences, holds, type PreferenceKey, preferencesIn } from './appPreferences'

/*
 * The desktop app's own preferences, kept in the profile beside its database
 * as desktop.json, so a test's profile keeps its own: the app's icon,
 * where Althar shows while you work in another app, and the app's own
 * preferences (appPreferences.ts). Each is a key of its own; writing one
 * keeps the rest, one write at a time, and whole: a new file takes the old
 * one's place, its bytes on the disk before it has the name, so a write cut
 * short never leaves half of one. A file that can't be read now is left alone,
 * as its other keys would go; one that isn't an object is put beside it first.
 */

const fileIn = (profile: string) => join(profile, 'desktop.json')

interface FileIn {
  readonly kept: Record<string, unknown>
  /** It is there, and couldn't be read as an object. */
  readonly damaged: boolean
  /** It is there, and the system didn't give it. */
  readonly withheld?: unknown
}

/** What the file holds, nothing where there is none. */
const readFileIn = async (profile: string): Promise<FileIn> => {
  let text: string
  try {
    text = await readFile(fileIn(profile), 'utf8')
  } catch (error) {
    return (error as NodeJS.ErrnoException).code === 'ENOENT' ? { kept: {}, damaged: false } : { kept: {}, damaged: true, withheld: error }
  }
  try {
    const read: unknown = JSON.parse(text)
    const object = typeof read === 'object' && read !== null && !Array.isArray(read)
    return { kept: object ? (read as Record<string, unknown>) : {}, damaged: !object }
  } catch {
    return { kept: {}, damaged: true }
  }
}

/** What the file holds, or nothing where there is none or it isn't an object. */
export const readPreferences = async (profile: string): Promise<Record<string, unknown>> => (await readFileIn(profile)).kept

/* Writes in the order they were asked for, so two at once can't each keep the other's old value. */
let writing: Promise<unknown> = Promise.resolve()

/** Keeps one preference, and whatever else the file holds, making the profile where there is none. */
export const writePreference = (profile: string, key: string, value: unknown): Promise<void> => {
  const write = writing.then(async () => {
    const { kept, damaged, withheld } = await readFileIn(profile)
    if (withheld !== undefined) throw withheld
    if (damaged) await rename(fileIn(profile), `${fileIn(profile)}.damaged-${Date.now()}`)
    await mkdir(profile, { recursive: true })
    const next = `${fileIn(profile)}.${process.pid}.next`
    try {
      const file = await open(next, 'w')
      try {
        await file.writeFile(`${JSON.stringify({ ...kept, [key]: value }, null, 2)}\n`)
        await file.sync()
      } finally {
        await file.close()
      }
      await rename(next, fileIn(profile))
    } catch (error) {
      await unlink(next).catch(() => undefined)
      throw error
    }
  })
  writing = write.catch(() => undefined)
  return write
}

/**
 * The app's own preferences (appPreferences.ts), each as kept or where it
 * starts. A file that is there but can't be read keeps usage data, crash
 * reports and the command line off, and is written again so: the person may
 * have turned them off, and nothing else in it can be read back. The command
 * line, kept out where they never said, tells them how to let it in.
 */
export const readAppPreferences = async (profile: string): Promise<AppPreferences> => {
  const { kept, damaged } = await readFileIn(profile)
  if (!damaged) return preferencesIn(kept)
  await writePreference(profile, 'usageData', false)
    .then(() => writePreference(profile, 'crashReports', false))
    .then(() => writePreference(profile, 'commandLine', false))
    .catch(() => undefined)
  return { ...preferencesIn(kept), usageData: false, crashReports: false, commandLine: false }
}

/** Keeps one of the app's preferences, refusing a value its key can't hold. */
export const writeAppPreference = async <K extends PreferenceKey>(profile: string, key: K, value: unknown): Promise<AppPreferences[K]> => {
  if (!holds(key, value)) throw new Error(`Althar's ${key} can't be ${JSON.stringify(value)}.`)
  await writePreference(profile, key, value)
  return value
}
