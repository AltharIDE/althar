import { device } from '../../foundations/device'

/*
 * What Settings › Your account says: the person's profile, the ways they sign in, where they're signed in, deleting the
 * account, and signed out, by their choice or not. One table, so each part reads its words from it and a screen that
 * puts them together can say a few its own way.
 */

export interface YourAccountText {
  name: string
  handle: string
  /** A name left empty, or too long: said under the field as it is typed. */
  nameEmpty: string
  nameLong: string
  /** A handle that can't be one, said under the field as it is typed. */
  handleMalformed: string
  addPicture: string
  changePicture: string
  /** On the picture, as it is hovered: Add, or Change. */
  add: string
  change: string
  pictureMenu: string
  choosePicture: string
  removePicture: string

  ways: string
  addPasskey: string
  codeByEmail: string
  remove: string
  unlink: string
  more: (what: string) => string
  waysFailed: string

  places: string
  placesNote: string
  /** This computer, while the cloud's name for it isn't read. */
  here: string
  signOut: string
  signOutThere: string
  placesFailed: string
  tryAgain: string

  deleteTitle: string
  deleteNote: string
  deleteAccount: string
  deleteAsk: string
  deleteLine: (on: string) => string
  erased: string
  erasedWhat: (handle: string | undefined) => string
  stays: string
  staysWhat: string
  cancel: string
  deleteDo: string
  confirmTitle: string
  confirmLine: string
  openPageAgain: string
  confirmedDelete: string
  signInAgainTitle: string
  signInAgainLine: string
  /** Signed in again, as proof, to another account than the one it was asked of: nothing was done. */
  anotherAccount: string
  /** Which account is signed in isn't read yet, so nothing that can't be taken back is asked. */
  accountUnread: string
  banner: (on: string) => string
  cancelDeletion: string

  signInTitle: string
  signInLine: string
  signInLineAfter: string
  signIn: string
  signInAgain: string
  finish: string
  finishLine: string
  stillWork: string
  signedOut: string
  why: { readonly elsewhere: string; readonly ran_out: string }
  /** The window's line, wherever it is. */
  barWhy: { readonly elsewhere: string; readonly ran_out: string }
  barShort: string
  orMake: string
}

export const yourAccountText: YourAccountText = {
  name: 'Name',
  handle: 'Handle',
  nameEmpty: 'Your name can’t be empty.',
  nameLong: 'A name is at most 200 characters.',
  handleMalformed: 'Lowercase letters, numbers and single hyphens between them, up to 39 characters.',
  addPicture: 'Add a picture',
  changePicture: 'Change your picture',
  add: 'Add',
  change: 'Change',
  pictureMenu: 'Your picture',
  choosePicture: 'Choose another picture…',
  removePicture: 'Remove picture',

  ways: 'How you sign in',
  addPasskey: 'Add a passkey',
  codeByEmail: 'A code by email',
  remove: 'Remove',
  unlink: 'Unlink',
  more: (what) => `More for ${what}`,
  waysFailed: 'Althar couldn’t read how you sign in.',

  places: 'Where you’re signed in',
  placesNote: 'Signing one out ends its sign-in there. Its projects stay on it and keep working.',
  here: device.This,
  signOut: 'Sign out',
  signOutThere: 'Sign out there',
  placesFailed: 'Althar couldn’t read where you’re signed in.',
  tryAgain: 'Try again',

  deleteTitle: 'Delete your account',
  deleteNote: `Erased 30 days after you ask, and you can cancel until then. Your projects on ${device.this} stay.`,
  deleteAccount: 'Delete account…',
  deleteAsk: 'Delete your Althar account?',
  deleteLine: (on) => `It’s deleted on ${on}. Until then, you can cancel it in Settings.`,
  erased: 'Erased',
  erasedWhat: (handle) =>
    handle === undefined
      ? 'Your profile, your email address and your ways to sign in'
      : `Your profile, @${handle}, your email address and your ways to sign in`,
  stays: 'Stays',
  staysWhat: `Your projects on ${device.this} and everything in them`,
  cancel: 'Cancel',
  deleteDo: 'Delete account',
  confirmTitle: 'Confirm it’s you',
  confirmLine: 'Althar opened a page in your browser. Confirm with your passkey there, then come back: it’s deleted once you have.',
  openPageAgain: 'Open the page again',
  confirmedDelete: 'I’ve confirmed it',
  signInAgainTitle: 'Sign in again to delete it',
  signInLineAfter: 'Signed out. Your projects here are as they were.',
  signInAgainLine: `You signed in on ${device.this} more than 10 minutes ago. Sign in again, and it’s deleted once you have.`,
  anotherAccount: 'You signed in to another Althar account, so nothing was changed.',
  accountUnread: 'Althar is still reading which account this is. Try again in a moment.',
  banner: (on) => `Your account will be deleted on ${on}.`,
  cancelDeletion: 'Cancel deletion',

  signInTitle: 'Sign in to Althar',
  signInLine: `Or make an account, free, in your browser. Your projects stay on ${device.this} either way.`,
  signIn: 'Sign in',
  signInAgain: 'Sign in again',
  finish: 'Finish in your browser',
  finishLine: 'Sign in there, and check that the page shows this code.',
  stillWork: 'Your projects here still work.',
  signedOut: 'Signed out',
  why: {
    elsewhere: 'You were signed out from elsewhere',
    ran_out: 'Your sign-in here ran out',
  },
  barWhy: {
    elsewhere: 'Signed out of Althar from elsewhere',
    ran_out: 'Your Althar sign-in ran out',
  },
  barShort: 'Signed out of Althar',
  orMake: 'Or make an account',
}
