import { type DictationTrayText } from '@althar/ui/composer'
import { chord, keys } from '@althar/ui/foundations'
import { type DictationSettingsText } from '@althar/ui/setup'
import { words } from '@althar/words'

import { device } from '../words/device'

/** The shortcut that starts and stops dictation anywhere in the window, as this system writes it. It clashes with no default of macOS, Windows or Linux, nor with any of Althar's own (⌘D is a task's diff, ⌘⇧C comments on a page). */
export const SHORTCUT = chord(keys.mod, keys.shift, 'D')

/*
 * Dictation's words for each system. The kit's own are the Mac's; Windows
 * and Linux name their machine and their settings in their own way, and
 * Linux has no settings Althar can open, so it says where to look instead.
 */

const said = words.app.conversation.dictationText

const windows: Partial<DictationTrayText> = said.windows

const linux: Partial<DictationTrayText> = said.linux

export const trayText = (platform: string): Partial<DictationTrayText> => {
  if (platform === 'win32') return windows
  if (platform === 'darwin') return {}
  return linux
}

/** The Settings section's words for each system: the same names the tray uses, and this computer by its own name. */
export const settingsText = (platform: string): Partial<DictationSettingsText> => {
  const here = platform === 'win32' ? said.thisPc : platform === 'darwin' ? said.thisMac : device.this
  const base: Partial<DictationSettingsText> = {
    absent: (name, size) => said.absent(name, here, size),
    partial: (name, onDisk, size) => said.partial(name, here, onDisk, size),
  }
  if (platform === 'win32')
    return {
      ...base,
      denied: said.windowsDenied,
      openSettings: said.openSettings,
    }
  return base
}

/** Bytes, as the tray says them: megabytes, or gigabytes from a thousand of them. */
export const bytes = (n: number) => {
  const mb = n / 1_000_000
  return mb >= 1000 ? said.gigabytes(mb / 1000) : said.megabytes(Math.max(1, Math.round(mb)))
}

/** How long is left, as the tray says it, from what is left and how fast it comes. */
export const timeLeft = (left: number, perSecond: number) => {
  if (!(perSecond > 0)) return undefined
  const seconds = Math.ceil(left / perSecond)
  return seconds < 60 ? said.aboutSeconds(Math.max(1, seconds)) : said.aboutMinutes(Math.ceil(seconds / 60))
}

/** A recording’s length, as the composer’s clock shows it: 0:12. */
export const lengthOf = (seconds: number) => `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`
