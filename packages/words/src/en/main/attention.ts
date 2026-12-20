/* Notifications and what needs the person outside the window. */

export const attention = {
  notifications: {
    /**
     * The title of a notification from a workspace on another computer: the workspace's name as the person keeps it (undefined
     * where it isn't known), then what the workspace says.
     */
    fromHome: (home: string | undefined, title: string) => `${home ?? 'Another computer'}: ${title}`,
    /** The notification Settings › Notifications sends as a test: it shows only where they're on, so its title says so. */
    test: { title: 'Notifications are on', body: 'This is how Althar tells you something needs you.' },
  },
  awake: {
    /** Why Althar keeps the computer from sleeping, where the desktop lists what does (its power menu, or what it asks about at logout). */
    reason: 'Work is running',
  },
}
