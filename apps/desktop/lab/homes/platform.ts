/*
 * The lab is Althar on a Mac, or on a PC with WSL (?pc): the kit reads the
 * system once, as it loads, so this runs before anything imports it, and the
 * bar's P loads the page again on the other.
 */
export const onPc = new URLSearchParams(location.search).has('pc')
;(window as unknown as { althar: { platform: string } }).althar = { platform: onPc ? 'win32' : 'darwin' }
