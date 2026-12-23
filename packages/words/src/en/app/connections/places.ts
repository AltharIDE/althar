/* features/phones, elsewhere, repositories; shared/relay, account. */

import { formats } from '../../../formats'

const { list, number, plural } = formats('en-GB')

/** Pairing a phone (usePairing). */
const pairing = {
  noAnswer: 'The workspace didn’t answer. Try again.',
  today: 'Today',
  yesterday: 'Yesterday',
  /** Where phones reach the workspace; `anywhere` where the relay is on too. */
  sameWifi: (host: string, anywhere: boolean) =>
    `Phones on the same Wi-Fi reach it, at ${host}${anywhere ? ', and from anywhere through Althar’s relay.' : '.'}`,
  reach: (host: string, anywhere: boolean) => `Phones reach it at ${host}${anywhere ? ', and from anywhere through Althar’s relay.' : '.'}`,
}

/** Pair a phone… (PhonesDialog). */
const phonesDialog = {
  soon: {
    title: 'The Althar phone app isn’t in the app stores yet',
    body: 'It’s coming very soon.',
  },
  title: (home: string) => `Pair a phone with ${home}`,
  paired: 'Paired with a code',
}

/**
 * A phone's approvals (useApprovals, ADR-119): where its approval key is kept, as enrollment proved it, and what each
 * approval asks for on it, as they sit in a sentence ("Kept in the Secure Enclave", "asking for Face ID or Touch ID").
 */
const approvals = {
  kept: {
    secure_enclave: 'the Secure Enclave',
    strongbox: 'StrongBox',
    tee: 'the phone’s secure hardware',
    software: 'software only',
    unknown: 'a place it didn’t say',
  },
  unlock: {
    /** An iPhone's face or finger. */
    biometric_ios: 'Face ID or Touch ID',
    biometric_android: 'a fingerprint or face',
    biometric: 'a face or fingerprint',
    passcode: 'its passcode',
    unknown: 'its unlock',
  },
}

/** What other tools left, on the kit's tiles (tiles, useElsewhere). */
const elsewhere = {
  heading: 'Already under way',
  line: 'What other tools left in its folders. Nothing there changes.',
  /** A new project's foot: what making it brings in too. */
  andThen: (go: string) => `Then ${go.charAt(0).toLowerCase()}${go.slice(1)}.`,
  names: {
    conductor: 'Conductor',
    orca: 'Orca',
    t_three_code: 'T3 Code',
    paradev: 'Paradev',
    cursor: 'Cursor',
    codex: 'Codex',
    claude_code: 'Claude Code',
    hand: 'By hand',
  },
  worktrees: 'Worktrees',
  setup: 'Setup',
  conversations: 'Conversations',
  worktreeCount: (n: number) => plural(n, { one: '1 worktree', other: `${number(n)} worktrees` }),
  conversationCount: (n: number) => plural(n, { one: '1 conversation', other: `${number(n)} conversations` }),
  uncommitted: (n: number) => plural(n, { one: '1 file not committed', other: `${number(n)} files not committed` }),
  unpushed: (n: number) => `${number(n)} not pushed`,
  detached: 'detached',
  archived: 'Archived there',
  setupOf: (tool: string) => `${tool}’s setup`,
  prompts: (n: number) => plural(n, { one: '1 prompt', other: `${number(n)} prompts` }),
  ranIn: (name: string) => `in ${name}`,
  last: (when: string) => `Last worked on ${when}`,
  /** What the main button brings in, counted. */
  bring: (worktrees: number, setups: number, conversations: number) => {
    const parts = [
      worktrees === 0 ? null : plural(worktrees, { one: '1 worktree', other: `${number(worktrees)} worktrees` }),
      setups === 0 ? null : plural(setups, { one: '1 setup', other: `${number(setups)} setups` }),
      conversations === 0 ? null : plural(conversations, { one: '1 conversation', other: `${number(conversations)} conversations` }),
    ].filter((one) => one !== null)
    return parts.length === 0 ? null : `Bring in ${list(parts)}`
  },
  /** A tool's setup of a repository, by name, among what was picked. */
  setupFor: (tool: string, repository: string) => `${tool}’s setup for ${repository}`,
  /** A conversation, by its title, among what was picked. */
  conversation: (title: string) => `“${title}”`,
}

/** A bringing in the runtime never got (UnsentBringIn). */
const unsentBringIn = { title: 'Nothing picked from other tools came in' }

/** A repository's own page (RepositoryPage). */
const repositoryPage = {
  here: (place: string) => `On ${place}`,
  notHere: (place: string) => `Not on ${place}`,
  goesTo: 'Its work goes to',
  stays: (place: string) => `Stays on ${place}`,
  open: (host: string) => `Open on ${host}`,
  connect: (host: string) => `Connect ${host}`,
  signInAgain: (host: string) => `Sign in to ${host} again`,
  /** Who opens its pull requests, where Althar can't. */
  what: {
    'not-connected': 'You open its pull requests until Althar is connected there.',
    'sign-in-again': 'You open its pull requests until you sign in again.',
    unknown: 'You open its pull requests: Althar doesn’t connect to this host.',
  },
  pushTo: 'Push to…',
  putOn: (name: string) => `Put ${name} on a host`,
  newOn: (thing: string, host: string) => `A new ${thing} on ${host}`,
  connectFor: (host: string) => `Connect ${host}…`,
  forks: 'It forks',
  /** The repository it forks, where its clone calls it something other than upstream. */
  calledAs: (remote: string) => `Your clone calls it ${remote}`,
  noRemote: 'Your clone has no remote for it',
  addRemote: 'Add remote',
  target: 'Pull requests open on',
  targetLabel: (name: string) => `Where ${name}’s pull requests open`,
  upstreamBranches: (upstream: string) => `${upstream}, branches too`,
  noPush: (upstream: string) => `You can’t push to ${upstream} yet. Its owners can give you access.`,
  toward: 'Work toward',
  towardLabel: (name: string) => `Work toward in ${name}`,
  towardNote: 'New tasks start from this branch and open their pull requests into it. Tasks already made keep theirs.',
  leaveOut: (name: string) => `Leave ${name} out of the project`,
  keeps: (tasks: number) => plural(tasks, { one: 'The task using it keeps it', other: `The ${number(tasks)} tasks using it keep it` }),
}

/** A project's repositories, in its settings (Repositories). */
const repositories = {
  /** Under the heading's ⓘ: what they are, and where tasks work, never in the person's own. */
  note: (place: string, worktrees: string | null) =>
    `Where each is on ${place}, and the host its work goes to. Tasks work in their own worktrees${
      worktrees === null ? '' : `, in ${worktrees}`
    }, never in yours.`,
  map: (place: string) => ({ here: `On ${place}`, elsewhere: `Not on ${place}`, staysHere: `Its work stays on ${place}.` }),
}

/** The repositories' view model (useRepositories). */
const useRepositories = {
  notFolder: (name: string, device: string) => `${name} isn’t a folder on ${device}.`,
}

/** Reach this computer from anywhere (useRelay). */
const relay = {
  refused: 'Althar’s relay refused this computer.',
  /** When a phone missed the workspace, as a person says it. */
  missedToday: (time: string) => `today at ${time}`,
  missedOn: (day: string, time: string) => `on ${day} at ${time}`,
}

/** Signing in to the person's Althar account (useCloudSignIn). */
const cloudSignIn = {
  ranOut: 'That code ran out. Try again.',
  unknown: 'This Althar can’t show how the sign-in stands. Update it, and try again.',
}

/** Settings › Your account, signed in (useCloudAccount). */
const cloudAccount = {
  codeByEmail: 'A code by email',
  added: (day: string) => `Added ${day}`,
  lastUsed: (when: string) => `Last used ${when}`,
  linked: (day: string) => `Linked ${day}`,
  here: (device: string, day: string) => `${device} · Signed in ${day}`,
  seen: (when: string, how?: string) => `Last seen ${when}${how === undefined ? '' : ` · signed in ${how}`}`,
  browser: 'In a browser',
  aComputer: 'A computer',
  /** How a place signed in, after “signed in”. */
  methods: {
    passkey: 'with a passkey',
    email_code: 'with a code by email',
    github: 'with GitHub',
    google: 'with Google',
    apple: 'with Apple',
  },
}

export const places = {
  pairing,
  phonesDialog,
  approvals,
  elsewhere,
  unsentBringIn,
  repositoryPage,
  repositories,
  useRepositories,
  relay,
  cloudSignIn,
  cloudAccount,
}
