/* Settings › Agents: an agent's accounts, how work chooses among them, and signing one in. */

/** An agent's accounts. */
interface AccountsText {
  label: (agent: string) => string
  title: string
  order: string
  plan: string
  key: string
  signedOut: string
  checking: string
  out: (back: string) => string
  /** When its sign-in ends, at the latest: the date its agent gives. */
  ends: (at: string) => string
  signIn: string
  signInAgain: string
  /** What signing the usual folder's account in again does: the agent's own command, which reads the same folder, follows. */
  signInAgainUsual: (agent: string) => string
  signOut: string
  /** What signing the usual folder's account out does: the agent's own command is signed out with it. */
  signOutUsual: (agent: string) => string
  /** A provider within the agent that refused its sign-in, as the button that signs it in. */
  providerSignIn: (provider: string) => string
  /** The same, where no sign-in can start from here. */
  providerOut: (provider: string) => string
  more: (name: string) => string
  /** The end of a paused account's line. */
  paused: string
  pause: string
  /** What pausing does: where work goes instead. */
  pauseNote: string
  resume: string
  resumeNote: string
  rename: string
  up: string
  down: string
  remove: string
  /** What removing does to one in a folder Althar made, to one another tool made, and to the usual folder's. */
  removeOwn: string
  removeAdopted: string
  removeUsual: (agent: string) => string
  /** In the removed one's place, for a moment: which, and the way to take it back. */
  removed: (name: string) => string
  undo: string
  nameField: string
  emptyName: string
  add: string
  /** With none yet: what will be here, and how one gets here. */
  none: string
  noneLine: (agent: string) => string
  /** What signs the first one in, where it can start from here. */
  firstSignIn: string
}

const accounts: AccountsText = {
  label: (agent) => `${agent} accounts`,
  title: 'Accounts',
  order: 'Work starts at the top',
  plan: 'on a plan',
  key: 'per use',
  signedOut: 'Signed out',
  checking: 'Checking…',
  out: (back) => `until ${back}`,
  ends: (at) => `sign-in ends by ${at}`,
  signIn: 'Sign in',
  signInAgain: 'Sign in again',
  signInAgainUsual: (agent) => `${agent}'s own command switches too`,
  signOut: 'Sign out',
  signOutUsual: (agent) => `Signs out ${agent}'s own command too`,
  providerSignIn: (provider) => `${provider}: sign in again`,
  providerOut: (provider) => `${provider}: signed out`,
  more: (name) => `More for ${name}`,
  paused: 'Paused',
  pause: 'Pause',
  pauseNote: 'No new work goes to it until you resume it',
  resume: 'Resume',
  resumeNote: 'Work can go to it again',
  rename: 'Rename',
  up: 'Move up',
  down: 'Move down',
  remove: 'Remove',
  removeOwn: 'Signs out and deletes its folder',
  removeAdopted: 'Its folder stays',
  removeUsual: (agent) => `${agent}'s own sign-in stays`,
  removed: (name) => `Removed ${name}`,
  undo: 'Undo',
  nameField: 'Name',
  emptyName: 'Give it a name',
  add: 'Add an account',
  none: 'No accounts yet',
  noneLine: (agent) => `Sign in to ${agent}, and its work runs on that account.`,
  firstSignIn: 'Sign in',
}

/** How new conversations choose among an agent's allowed accounts, by the strategy. */
const accountStrategies = {
  first: { label: 'Stay on the first account', note: 'Use the first signed-in account in Settings order. Automatic switching is off.' },
  most_room: { label: 'Least depleted first', note: 'Start with the most usage left. Switch accounts when usage runs low.' },
  least_room: { label: 'Most depleted first', note: 'Use the least usage left first, keeping accounts below 5% for later.' },
  random: { label: 'Random', note: 'Choose an available account at random for each new conversation.' },
  in_order: { label: 'Account order', note: 'Follow Settings order, skipping accounts without enough usage.' },
}

/** An account signing in, in the accounts list. */
interface AccountSignInText {
  fresh: string
  signingIn: (name: string) => string
  cancel: string
  leave: string
  continueWith: (plan: string) => string
  inTerminalWay: string
  terminal: string
  signInAs: (who: string) => string
  signInAgain: string
  or: string
  code: string
  key: (name: string) => string
  console: (name: string) => string
  /** A folder on this computer: `here` is what it is called (this Mac, this PC). */
  folder: (here: string) => string
  holds: (who: string) => string
  approveOn: (host: string) => string
  copyLink: string
  pasteCode: string
  pasteField: (host: string) => string
  continue: string
  emptyPaste: string
  another: string
  inTerminal: string
  runIt: string
  notYet: string
  unclear: string
  checkingAgain: string
  terminalAgain: string
  checkAgain: string
  finishTerminal: string
  enterAt: (page: string) => string
  waitingCode: string
  copyCode: string
  openPage: string
  lasts: (time: string) => string
  keyField: (name: string) => string
  addKey: string
  emptyKey: string
  keyBilled: string
  choose: string
  addIt: string
  checking: (agent: string) => string
  checkingKey: string
  nameField: string
  emptyName: string
  add: string
  done: string
  same: (name: string) => string
  sameHow: string
  tryAgain: string
}

const accountSignIn: AccountSignInText = {
  fresh: 'New account',
  signingIn: (name) => `Signing ${name} in`,
  cancel: 'Cancel signing in',
  leave: 'Cancel',
  continueWith: (plan) => `Continue with ${plan}`,
  inTerminalWay: 'Sign in from a terminal',
  terminal: 'In a terminal',
  signInAs: (who) => `Sign in as ${who}`,
  signInAgain: 'Sign in again',
  or: 'or',
  code: 'A code',
  key: (name) => name,
  console: (name) => name,
  folder: (here) => `A folder on ${here}`,
  holds: (who) => `The browser may still be signed in as ${who}: use another profile, or a code.`,
  approveOn: (host) => `Approve on ${host} in your browser`,
  copyLink: 'Copy the link',
  pasteCode: 'Paste a code',
  pasteField: (host) => `The code ${host} showed`,
  continue: 'Continue',
  emptyPaste: 'Paste the code first',
  another: 'Another way',
  inTerminal: 'Finish signing in from the terminal',
  runIt: 'Run this in a terminal to sign in',
  notYet: 'Not signed in yet.',
  unclear: 'Couldn’t tell if it signed in.',
  checkingAgain: 'Checking…',
  terminalAgain: 'Open the terminal again',
  checkAgain: 'Check again',
  finishTerminal: 'Then come back here.',
  enterAt: (page) => `Enter the code at ${page}`,
  waitingCode: 'Waiting for the code',
  copyCode: 'Copy the code',
  openPage: 'Open the page',
  lasts: (time) => `lasts ${time}`,
  keyField: (name) => name,
  addKey: 'Add key',
  emptyKey: 'Paste the key first',
  keyBilled: 'Billed per use to the key’s account',
  choose: 'Another folder…',
  addIt: 'Add it',
  checking: (agent) => `Checking who ${agent} signed in as…`,
  checkingKey: 'Checking the key…',
  nameField: 'Name this account',
  emptyName: 'Give it a name',
  add: 'Add account',
  done: 'Done',
  same: (name) => `That’s ${name} again`,
  sameHow: 'Use another browser profile, or a code.',
  tryAgain: 'Try again',
}

/** Signing in to GitHub Copilot: github.com, or a company's GitHub Enterprise address. */
const gitHubChoice = {
  continue: 'Continue with GitHub',
  useEnterprise: 'Use a GitHub Enterprise address…',
  /** Under Continue with GitHub, where a terminal opens to sign in. */
  inTerminal: 'Your terminal opens to sign in with GitHub. Usage is on your Copilot subscription.',
  /** The same, where the browser does. */
  inBrowser: 'GitHub will ask you to authorize Althar. Usage is on your Copilot subscription.',
  /** An example address, in the empty field. */
  placeholder: 'company.ghe.com',
  address: 'GitHub Enterprise address',
  submit: 'Continue',
  useGitHub: 'Use github.com',
  empty: 'Enter your GitHub Enterprise address.',
  hint: 'Use the address where you sign in to GitHub, such as company.ghe.com.',
}

export const accountWords = { accounts, accountStrategies, accountSignIn, gitHubChoice }
