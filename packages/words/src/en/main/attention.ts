/* Notifications and what needs the person outside the window. */

export const attention = {
  notifications: {
    /**
     * The title of a notification from a home on another computer: the home's name as the person keeps it (undefined
     * where it isn't known), then what the home says.
     */
    fromHome: (home: string | undefined, title: string) => `${home ?? 'Another computer'}: ${title}`,
  },
}
