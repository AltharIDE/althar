import { type AppIcon, shownIcon } from './appIcons'
import { readPreferences, writePreference } from '../preferences/preferences'

/*
 * The icon the person gave Althar, kept in the profile's desktop.json
 * (main/preferences/preferences.ts). What can be chosen, and until when, is appIcons.ts.
 */

/** The icon kept, or Cobalt where what is kept isn't an icon, or is a season's that is over. */
export const readAppIcon = async (profile: string, now: Date = new Date()): Promise<AppIcon> => {
  const { icon } = await readPreferences(profile)
  return shownIcon(icon, now)
}

/** Keeps the icon, and whatever else the file holds. */
export const writeAppIcon = (profile: string, icon: AppIcon) => writePreference(profile, 'icon', icon)
