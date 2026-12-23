/*
 * What this computer is called on screen, by the system Althar runs on:
 * a Mac, a PC with Windows, or a computer with Linux, and where each keeps
 * an app's count. The system never changes while the window is open, so it
 * is read once, from the preload; anywhere without it (the tests,
 * Storybook) is a Mac. The keys of the system are in keys.ts.
 */

import { type Words, words } from '@althar/words'

export type DeviceWords = Words['kit']['foundations']['devices']['mac']

/** The words for a system's computer, read when asked, so the main process has them in the locale it chose as it started. */
export const deviceWords = (platform: string): DeviceWords => {
  const { mac, windows, linux } = words.kit.foundations.devices
  return platform === 'darwin' ? mac : platform === 'win32' ? windows : linux
}

/** The system Althar runs on, as Node names it: darwin, win32, linux. */
export const platform: string =
  (typeof window === 'undefined' ? undefined : (window as { althar?: { platform?: string } }).althar?.platform) ?? 'darwin'

/** The words for this computer. */
export const device: DeviceWords = deviceWords(platform)
