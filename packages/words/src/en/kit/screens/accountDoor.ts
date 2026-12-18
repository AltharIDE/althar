/* AccountDoor’s folder: the sign-in on the first run and in Settings, and what an account brings. */

import { formats } from '../../../formats'

const { number } = formats('en-GB')

/** SignInCode: the code the browser confirms. */
interface SignInCodeText {
  /** The code, read out a letter at a time. */
  code: (code: string) => string
  asking: string
  waiting: string
  left: (time: string) => string
  copy: string
  openPage: string
  cancel: string
  ranOut: string
  newCode: string
}

export const signInCode: SignInCodeText = {
  code: (code) => `Code ${code.replace(/-/g, '').split('').join(' ')}`,
  asking: 'Asking Althar Cloud for a code',
  waiting: 'Waiting for your browser',
  left: (time) => `${time} left`,
  copy: 'Copy',
  openPage: 'Open the page again',
  cancel: 'Cancel',
  ranOut: 'That code ran out.',
  newCode: 'Get a new code',
}

/** AccountDoor: the two ways in on the first run. */
interface AccountDoorText {
  welcome: string
  line: string
  local: string
  localNote: string
  signIn: string
  signInNote: string
  stays: string
  why: string
  finish: string
  finishLine: string
  stopped: string
  stoppedLine: string
  failed: string
  tryAgain: string
  localInstead: string
  greet: (first: string) => string
  signedInLine: (email: string) => string
  go: string
  code?: Partial<SignInCodeText>
}

export const accountDoor = (thisDevice: string): AccountDoorText => ({
  welcome: 'Welcome to Althar',
  line: `Use it on ${thisDevice}, free and with no account. Or sign in for more.`,
  local: `Use Althar on ${thisDevice}`,
  localNote: 'Free, with no account. You can sign in later, in Settings.',
  signIn: 'Sign in to Althar',
  signInNote: 'Or make an account, free. Be first to get what’s next.',
  stays: `Your projects stay on ${thisDevice} either way.`,
  why: 'With an Althar account',
  finish: 'Finish in your browser',
  finishLine: 'Sign in there, then check that the page shows this code.',
  stopped: 'Nothing was signed in',
  stoppedLine: 'The code didn’t match in your browser, so the sign-in stopped.',
  failed: 'Couldn’t sign in',
  tryAgain: 'Try again',
  localInstead: `Use Althar on ${thisDevice} instead`,
  greet: (first) => `Welcome, ${first}`,
  signedInLine: (email) => `Signed in as ${email}. Nothing on ${thisDevice} was uploaded.`,
  go: 'Continue',
})

/** CloudAccountPanel: Settings › Your account’s sign-in, which says some of the door’s words. */
interface CloudAccountPanelText {
  signIn: string
  signInNote: string
  signInButton: string
  finish: string
  finishLine: string
  stopped: string
  tryAgain: string
  signOut: string
  stays: string
  brings: string
  code?: Partial<SignInCodeText>
}

export const cloudAccountPanel = (thisDevice: string): CloudAccountPanelText => {
  const door = accountDoor(thisDevice)
  return {
    signIn: door.signIn,
    signInNote: 'Or make an account, free, in your browser.',
    signInButton: 'Sign in',
    finish: door.finish,
    finishLine: door.finishLine,
    stopped: door.stoppedLine,
    tryAgain: door.tryAgain,
    signOut: 'Sign out',
    stays: door.stays,
    brings: 'What an account brings',
  }
}

/** CloudBenefits: what an Althar account brings, a tile each. */
interface CloudBenefitsText {
  label: string
  soon: string
}

export const cloudBenefits: CloudBenefitsText = { label: 'What an Althar account brings', soon: 'Soon' }

/** Each of what an account brings, by its key: its name, its line, and where it is here already, saying so. */
export const cloudBenefitsOffered = {
  anywhere: {
    title: 'This computer, from anywhere',
    line: 'Your phone and other computers reach it through Althar’s relay, encrypted end to end. Free.',
    now: 'Now, free',
  },
  workspaces: { title: 'Cloud workspaces', line: 'Your projects in a workspace Althar runs for you, always on, with your laptop shut.' },
  sandboxes: { title: 'Cloud sandboxes', line: 'Tasks run in sandboxes of their own in Althar Cloud, while this computer sleeps.' },
  teams: { title: 'Teams and multiplayer', line: 'One project for your whole team: one board, everyone’s agents. On team plans.' },
}

/** The words drawn in the tiles’ pictures: a workspace Althar runs, and tasks in sandboxes. */
export const cloudBenefitsPictures = {
  home: 'Your home',
  online: 'Online',
  running: (n: number) => `${number(n)} running`,
  region: 'Althar Cloud · Frankfurt',
  cloud: 'Althar Cloud',
  asleep: 'Asleep',
  /** Made-up tasks. */
  refunds: 'Partial refunds',
  webhooks: 'Webhook retries',
  checkout: 'Flaky checkout test',
}
