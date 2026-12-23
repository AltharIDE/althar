import { wordsIn } from '@althar/words'

/*
 * The language main chose, as the runtime's process reads it for what it says to the person itself: why the relay
 * stopped, why a keychain didn't open. That process as a whole stays on English, since what the runtime writes into a task's record and tells agents isn't the
 * window's words; these lines alone are in the language the main process chose.
 */

let tag = process.env.ALTHAR_LOCALE_IN_USE ?? 'en'

/** The main process's word that the person changed the language. */
export const sayIn = (next: string) => {
  tag = next
}

export const said = () => wordsIn(tag).main.processes
