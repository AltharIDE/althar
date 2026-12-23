import { createContext, useContext } from 'react'

/*
 * Whether a setting is drawn on a settings page (SettingsLayout), where its section's rows sit on a white panel of
 * their own, or somewhere that gives them its own frame, as an opened module of the Control Center does.
 */

export const InSettingsPage = createContext(false)

/** True on a settings page: the settings system draws its parts. */
export const useInSettingsPage = (): boolean => useContext(InSettingsPage)
