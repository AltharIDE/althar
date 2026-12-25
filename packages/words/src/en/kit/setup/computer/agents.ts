/* Settings › Agents: the agents on this computer and those that aren't, their models, their own setup, and others to connect. */

import { formats } from '../../../../formats'

const { number } = formats('en-GB')

/** A download of one version from its maker's own address: who from, and which. */
interface Pinned {
  from: string
  version: string
}

/** More agents: the ACP registry's, and commands the person added. */
const agentCatalog = {
  title: 'More agents',
  intro: 'Install one of the agents Althar runs, or connect another from the ACP registry or by its own command.',
  /** The same, once commands are added, with what a check sends. */
  introAndChecks:
    'Install one of the agents Althar runs, or connect another from the ACP registry or by its own command. A check sends short prompts on the agent’s own account, so sign in with its own tools first.',
  browse: 'Browse agents',
  addCommand: 'Add command',
  added: 'Added agent connections',
  check: 'Check compatibility',
  edit: 'Edit',
  cancelAndRemove: 'Cancel and remove',
  remove: 'Remove',
  /** Why a check failed, by the command it is about. */
  reason: (name: string, reason: string) => `${name}: ${reason}`,
  /** How a saved command's check stands. */
  state: {
    unchecked: 'Not checked',
    checking: 'Checking compatibility…',
    ready: 'Available for work',
    failed: 'Compatibility check failed',
  },
  /** The form that saves a command: what is wrong with it, at its fields. */
  needsName: 'Give this connection a name.',
  needsCommand: 'Enter the agent’s executable or its full path.',
  argsNotJson: 'Use a JSON array of arguments, such as ["acp"].',
  argNotString: 'Each argument must be a string in a JSON array.',
  heldNotJson: 'Use a JSON object of options and their values.',
  heldNotString: 'Each held option needs a string value.',
  envNotJson: 'Use a JSON object of environment variables and values.',
  envInvalid: 'Each environment variable needs a valid name and a string value.',
  addTitle: 'Add an agent command',
  connectTitle: (name: string) => `Connect ${name}`,
  formNote: 'Save the command, then check its compatibility before using it for work.',
  close: 'Close',
  save: 'Save connection',
  name: 'Name',
  executable: 'Executable',
  arguments: 'Arguments',
  mode: 'Mode that asks before commands',
  readerMode: 'Mode for reading',
  modeNote: 'Use the agent’s mode identifiers. Leave a mode empty only if the agent exposes no modes.',
  sessionOptions: 'Session options',
  environment: 'Environment variables',
  modeOption: 'Mode option',
  modelOption: 'Model option',
  effortOption: 'Effort option',
  held: 'Options to keep fixed',
}

/** Browse agents: the ACP registry's, to connect. */
const catalogPicker = {
  title: 'Connect an agent',
  find: 'Search agents',
  label: 'Agent catalog',
  connect: (name: string) => `Connect ${name}`,
  guide: 'Setup',
  noBuild: 'No distribution for this device',
  refreshing: 'Refreshing the agent registry…',
  empty: 'No agents in the registry yet',
  emptyLine: 'Refresh it, or connect one by its own command.',
  noMatch: (query: string) => `No agents match “${query}”`,
  noMatchLine: 'Connect it by its own command instead.',
  refresh: 'Refresh registry',
  custom: 'Use a custom command',
}

/** An agent that isn't on this device. `here` is what this computer is called (this Mac, this PC). */
interface AgentInstallText {
  missing: (name: string, here: string) => string
  can: (name: string, size: string) => string
  canPinned: (name: string, size: string, pinned: Pinned) => string
  cannot: (name: string) => string
  noBuild: (name: string, here: string) => string
  notHere: (name: string) => string
  download: (name: string) => string
  downloading: (name: string, size: string) => string
  tryAgain: string
  yourself: string
  check: string
}

const agentInstall: AgentInstallText = {
  missing: (name, here) => `${name} isn’t on ${here}`,
  can: (name, size) => `${name}’s latest release, from GitHub, about ${size}.`,
  canPinned: (name, size, { from, version }) => `${name} ${version}, from ${from}, about ${size}.`,
  cannot: (name) => `Install ${name} with its own installer, then come back here.`,
  noBuild: (name, here) => `There’s no build of ${name} for ${here}, so it can’t run here.`,
  notHere: (name) => `Althar can’t download ${name} from this window.`,
  download: (name) => `Download ${name}`,
  downloading: (name, size) => `Downloading ${name}, about ${size}, and checking it…`,
  tryAgain: 'Try again',
  yourself: 'Install it yourself',
  check: 'Check again',
}

/** The agents not on this computer, a tile each. `here` is what this computer is called (this Mac, this PC). */
interface AgentsAwayText {
  title: (here: string) => string
  /** The list, read out. */
  label: (here: string) => string
  /** A tile's download, read out: Download OpenCode, 45 MB. */
  downloadNamed: (name: string, size: string) => string
  /** Where a download comes from, on its button's tooltip: a release's latest on GitHub, or one version its maker publishes. */
  downloadFrom: (pinned?: Pinned) => string
  downloading: (size: string) => string
  install: string
  installNamed: (name: string) => string
  tryAgain: string
  tryAgainNamed: (name: string, size: string) => string
}

const agentsAway: AgentsAwayText = {
  title: (here) => `Not on ${here}`,
  label: (here) => `Agents not on ${here}`,
  downloadNamed: (name, size) => `Download ${name}, ${size}`,
  downloadFrom: (pinned) => (pinned === undefined ? 'Its latest release, from GitHub' : `${pinned.version}, from ${pinned.from}`),
  downloading: (size) => `Downloading, ${size}…`,
  install: 'How to install',
  installNamed: (name) => `How to install ${name}`,
  tryAgain: 'Try again',
  tryAgainNamed: (name, size) => `Try again to download ${name}, ${size}`,
}

/** The agents' tabs: what is said after an agent's name. */
interface AgentTabListText {
  yours: string
  /** Said after an agent's name where it isn't on this machine. */
  away: string
  /** Said after an agent's name where the person turned it off. */
  off: string
}

/** `here` is what this computer is called: this Mac. */
const agentTabList = (here: string): AgentTabListText => ({ yours: 'needs you', away: `not on ${here}`, off: 'off' })

/** The chosen agent's panel. */
interface AgentTabPanelText {
  /** The switch's name, for a screen reader: Use OpenCode. */
  use: (agent: string) => string
  /** Under its head while it is off: what that means for its work. */
  off: (agent: string) => string
}

const agentTabPanel: AgentTabPanelText = {
  use: (agent) => `Use ${agent}`,
  off: (agent) => `No work goes to ${agent}: its models leave every picker, and its steps go to the next agent with room.`,
}

/** The parts of the person's own setup an agent doesn't load. */
interface OwnSetupText {
  title: string
  note: string
}

const ownSetup: OwnSetupText = {
  title: 'Didn’t load as written',
  note: 'From your own setup. Tasks go on without these, or without what they set, until you change the files.',
}

/** The models an agent offers, each switched on or off. */
interface ModelSwitchesText {
  title: string
  count: (on: number, all: number) => string
  list: (agent: string) => string
  search: string
  none: string
  empty: string
}

const modelSwitches: ModelSwitchesText = {
  title: 'Models',
  count: (on, all) => (on === all ? `all ${number(all)} used` : `${number(on)} of ${number(all)} used`),
  list: (agent) => `${agent} models`,
  search: 'Find a model',
  none: 'No model matches',
  empty: 'No models yet',
}

/** The agents on this machine that Althar can run, a row each. `here` is what this computer is called (this Mac, this PC). */
interface RuntimesText {
  checking: string
  signingIn: (name: string) => string
  signedOut: string
  waiting: (n: number) => string
  outOfUsage: (resets: string) => string
  movesTo: (to: string) => string
  waits: string
  missing: (here: string) => string
  noBuild: (here: string) => string
  outdated: (version: string, needs: string) => string
  signIn: string
  cancel: string
  check: string
  install: string
  update: string
  add: string
  download: string
  downloadNote: (name: string, size: string) => string
  pinnedNote: (name: string, size: string, pinned: Pinned) => string
  installing: (name: string, size: string) => string
  tryAgain: string
}

const runtimes: RuntimesText = {
  checking: 'Checking who it is signed in as…',
  signingIn: (name) => `Finish signing in to ${name} in your browser`,
  signedOut: 'Signed out',
  waiting: (n) => (n === 1 ? '1 task waits for it' : `${number(n)} tasks wait for it`),
  outOfUsage: (resets) => `Out of usage until ${resets}`,
  movesTo: (to) => `its work moves to ${to}`,
  waits: 'its work waits for the reset',
  missing: (here) => `Not installed on ${here}`,
  noBuild: (here) => `No build for ${here}`,
  outdated: (version, needs) => `Version ${version} · Althar needs ${needs} or later`,
  signIn: 'Sign in',
  cancel: 'Cancel',
  check: 'Check again',
  install: 'How to install',
  update: 'How to update',
  add: 'Connect another',
  download: 'Download',
  downloadNote: (name, size) => `${name}’s latest release, from GitHub, about ${size}.`,
  pinnedNote: (name, size, { from, version }) => `${name} ${version}, from ${from}, about ${size}.`,
  installing: (name, size) => `Downloading ${name}, about ${size}, and checking it…`,
  tryAgain: 'Try again',
}

export const agentWords = {
  agentCatalog,
  catalogPicker,
  agentInstall,
  agentsAway,
  agentTabList,
  agentTabPanel,
  ownSetup,
  modelSwitches,
  runtimes,
}
