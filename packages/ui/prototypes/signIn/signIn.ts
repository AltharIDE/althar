import { device } from '../../src/foundations/device'

/*
 * Signing in to Althar itself, as direction C of the cloud's screens has it: the app starts the sign-in and shows a
 * short code; the browser, opened on althar.ai/device with it, signs the person in (a passkey, or a code by email,
 * or GitHub, Google, Apple) and only confirms that same code. Then the app hears it and comes forward. Nothing is
 * uploaded, and no account is needed: staying on this computer is a choice of its own, never a lesser one.
 *
 * Its state and words; each piece each direction places is a file of its own: the offer, the code as it waits or once
 * run out, and who is signed in.
 */

export type SignIn =
  | { readonly kind: 'offer' }
  /** The code shown, waiting on the browser: how many seconds it still works. */
  | { readonly kind: 'code'; readonly code: string; readonly left: number }
  | { readonly kind: 'ranOut'; readonly code: string }
  | { readonly kind: 'signedIn' }

export const CODE = 'KX4-27Q'
export const NEXT_CODE = 'R7M-4PW'
export const PAGE = 'althar.ai/device'
export const PERSON = { name: 'Mara Okafor', email: 'mara@kestrel.dev', initials: 'MO' }

/** An invitation the app was opened from: the team, who sent it, and to whom. */
export const INVITE = {
  team: 'Kestrel Labs',
  initials: 'KL',
  from: 'Ada Park',
  email: 'mara@kestrel.dev',
  until: '13 December',
  projects: ['kestrel-api', 'kestrel-web', 'harbor'],
  people: 12,
}

export const words = {
  /** What an account is for, and what doesn't change. */
  why: 'Reach this computer from anywhere, free, and be first to get what’s next.',
  stays: 'Your projects stay on this computer either way.',
  local: 'Use Althar on this computer',
  localNote: 'Free, with no account. You can sign in later, in Settings.',
  signIn: 'Sign in to Althar',
  more: 'More with an Althar account',
  signInNote: 'Or make an account, in your browser.',
  signInShort: 'Sign in',
  choiceSignIn: 'Sign in or make an account',
  choiceSignInNote: 'In your browser, with a passkey or a code by email.',
  finish: 'Finish in your browser',
  finishLine: 'Sign in there, or make your account, and check that the page shows this code.',
  waiting: 'Waiting for your browser',
  openAgain: 'Open the page again',
  copy: 'Copy the code',
  cancel: 'Cancel',
  ranOut: 'That code ran out. Codes work for 10 minutes.',
  newCode: 'Get a new code',
  signedIn: 'You’re signed in',
  signedInLine: `${device.This} is linked to your account. Nothing on it was uploaded.`,
  without: 'Continue without an account',
  signOut: 'Sign out',
}

export const minutes = (seconds: number) => `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`
