/* Settings › MCP servers and Skills, and what other tools left to bring in. */

import { formats } from '../../../../formats'

const { number, plural, list } = formats('en-GB')

/** The roles a server or skill loads in. */
type Role = 'lead' | 'reviewer' | 'coordinator'

/** What the server and skill tiles share: who gets one and where. */
interface ToolWordsText {
  /** Each role, as a switch names it. */
  roles: Record<Role, string>
  /** Who gets it, in a few words: Leads and reviewers only; nothing where every role does. */
  whoGets: (roles: readonly Role[]) => string
  /** Where it isn't given, from the projects pressed out and those left in: not in fnt, only in ledger; nothing where every project gets it. */
  where: (off: readonly string[], on: readonly string[]) => string
  /** Given to no role. */
  off: string
  /** Who gets it and where, on one line. */
  reach: (who: string, where: string) => string
  /** A role's switch, for a screen reader: Leads get linear. */
  roleGets: (role: Role, name: string) => string
  /** The projects' marks, as a group. */
  projectsFor: (name: string) => string
  whoGetsLabel: string
  projectsLabel: string
  /** Names in a sentence: Codex and OpenCode. */
  and: (names: readonly string[]) => string
  loading: string
  retry: string
  /** The group of a repository's own. */
  inRepository: (project: string) => string
  back: string
}

/** The roles in the order they are said. */
const ROLES: readonly Role[] = ['lead', 'reviewer', 'coordinator']
const ROLES_IN_A_LINE: Record<Role, string> = { lead: 'leads', reviewer: 'reviewers', coordinator: 'the coordinator' }
const sentence = (words: string) => words.charAt(0).toUpperCase() + words.slice(1)
/** Two names said, more counted: a tile's line stays whole however many projects there are. */
const some = (names: readonly string[]) => (names.length <= 2 ? list(names) : `${number(names.length)} projects`)

const toolWords: ToolWordsText = {
  roles: { lead: 'Leads', reviewer: 'Reviewers', coordinator: 'The coordinator' },
  // Every role is the usual, and the usual isn't said: a tile's line is only for what differs.
  whoGets: (roles) =>
    roles.length === ROLES.length ? '' : `${list(ROLES.filter((role) => roles.includes(role)).map((role) => ROLES_IN_A_LINE[role]))} only`,
  where: (off, on) =>
    off.length === 0 ? '' : on.length === 0 ? 'in no project' : on.length < off.length ? `only in ${some(on)}` : `not in ${some(off)}`,
  off: 'Off',
  reach: (who, where) => sentence([who, where].filter((part) => part !== '').join(' · ')),
  roleGets: (role, name) =>
    role === 'coordinator' ? `The coordinator gets ${name}` : `${role === 'lead' ? 'Leads' : 'Reviewers'} get ${name}`,
  projectsFor: (name) => `Projects that get ${name}`,
  whoGetsLabel: 'Who gets it',
  projectsLabel: 'Projects',
  and: (names) => list(names),
  loading: 'Reading what your agents have…',
  retry: 'Try again',
  inRepository: (project) => `In ${project}’s repository`,
  back: 'Back',
}

/** Settings › MCP servers, as tiles. */
interface ServerTilesText {
  failed: string
  twoWays: (agent: string) => string
  /** Who isn't signed in: all of those that run it, or some. */
  notSignedIn: (agents: readonly string[], all: boolean) => string
  add: string
  noneTitle: string
  noneLine: string
  oftenAdded: string
  another: string
  /** A starter tile, for a screen reader: Add github. */
  addStarter: (name: string) => string
  outside: string
  same: string
  changed: string
  copied: (name: string, from: string, to: string) => string
  tookOut: (name: string, from: string) => string
  undo: string
  putBack: string
  undone: string
  keepTitle: string
  keepWhat: string
  keepLater: string
  adds: (names: string) => string
  nothingToAdd: string
  leaves: string
  leave: readonly string[]
  copy: string
  turnOn: string
  cancel: string
  offTitle: string
  offWhat: (n: number) => string
  takeBack: string
  keepThem: string
}

const serverTiles: ServerTilesText = {
  failed: 'Failed to start',
  twoWays: (agent) => `${agent} runs it another way`,
  notSignedIn: (agents, all) =>
    all
      ? 'Not signed in yet'
      : plural(agents.length, { one: `${list(agents)} isn’t signed in`, other: `${list(agents)} aren’t signed in` }),
  add: 'Add a server',
  noneTitle: 'No MCP servers yet',
  noneLine: 'Add one here, or to any of your agents: Althar reads each one’s own file.',
  oftenAdded: 'Often added',
  another: 'Another server',
  addStarter: (name) => `Add ${name}`,
  outside: 'Your agents outside Althar',
  same: 'Same servers everywhere',
  changed: 'What it changed',
  copied: (name, from, to) => `You added ${name} to ${from}. Copied to ${to}.`,
  tookOut: (name, from) => `You took ${name} out of ${from}. It stays out there.`,
  undo: 'Undo',
  putBack: 'Put it back',
  undone: 'Undone',
  keepTitle: 'Give your agents the same servers?',
  keepWhat:
    'Althar writes each server into Claude Code’s, Codex’s and OpenCode’s own settings, so each has them when you use it on its own.',
  keepLater: 'A server you add to one later goes to the others. Each agent picks up a change when it next starts.',
  adds: (names) => `Adds ${names}`,
  nothingToAdd: 'Nothing to add',
  leaves: 'It leaves alone',
  leave: [
    'A server already in an agent, set up as you set it, on or off.',
    'One you take out of an agent: it stays out there.',
    'Sign-ins and tokens. Each agent signs in on its own; a token is copied as the name of its variable, never its value.',
  ],
  copy: 'It keeps a copy of each file before changing it, and turning it off can take back what it added.',
  turnOn: 'Turn on',
  cancel: 'Cancel',
  offTitle: 'Stop giving them the same servers?',
  offWhat: (n) =>
    n === 0
      ? 'It added nothing to your agents’ settings.'
      : `It added ${plural(n, { one: '1 server', other: `${number(n)} servers` })} to your agents’ settings. They can stay, or come out of each.`,
  takeBack: 'Take them out',
  keepThem: 'Leave them in',
}

/** A server, opened in place of the page. */
interface ServerSheetText {
  tools: (n: number) => string
  lastStart: string
  /** Why it failed, said by an agent. */
  failedIn: (agent: string, why: string) => string
  runs: string
  /** Under who gets it: that reviewers aren't given it, whatever is ticked. Its first sentence shows, the rest under its ⓘ. */
  readersRefused: string
  files: string
  reading: string
  tag: Record<'yours' | 'copied' | 'differs' | 'out' | 'missing' | 'cant', string>
  missing: string
  takeOut: string
  putBack: string
  useThisWay: string
  /** The file's actions, for a screen reader, with the agent named. */
  takeOutOf: (name: string, agent: string) => string
  putBackIn: (name: string, agent: string) => string
  useThisWayOf: (agent: string) => string
  signedIn: string
  signIn: string
  /** A Sign in button's whole name: Sign in to linear in Codex. */
  signInTo: (name: string, agent: string) => string
  /** Said before lines, since their colour and stroke aren't seen by everyone. */
  copiedLines: string
  keptOutLines: string
  repository: string
  remove: string
  removeTitle: (name: string) => string
  removeFrom: (agents: string) => string
  removeConfirm: string
  cancel: string
}

const serverSheet: ServerSheetText = {
  tools: (n) => plural(n, { one: '1 tool', other: `${number(n)} tools` }),
  lastStart: 'Last start',
  failedIn: (agent, why) => `${agent}: ${why}`,
  runs: 'Runs',
  readersRefused:
    'Althar gives reviewers no server, even one that only reads. Nor the lead of a pull request’s review. Turning Reviewers on here changes nothing; other leads and the coordinator get it as usual. An agent that loads servers from its own files may still have one, and is refused its tools when it asks.',
  files: 'In each agent’s own file',
  reading: 'Reading each agent’s file…',
  tag: { yours: 'Yours', copied: 'Copied by Althar', differs: 'Its own way', out: 'Kept out', missing: '', cant: '' },
  missing: 'Not in its settings',
  takeOut: 'Take it out',
  putBack: 'Put it back',
  useThisWay: 'Use this way everywhere',
  takeOutOf: (name, agent) => `Take ${name} out of ${agent}`,
  putBackIn: (name, agent) => `Put ${name} back in ${agent}`,
  useThisWayOf: (agent) => `Use ${agent}’s way everywhere`,
  signedIn: 'Signed in',
  signIn: 'Sign in',
  signInTo: (name, agent) => `Sign in to ${name} in ${agent}`,
  copiedLines: 'Lines Althar copied:',
  keptOutLines: 'Lines kept out, as they would be:',
  repository: 'The repository',
  remove: 'Remove…',
  removeTitle: (name) => `Remove ${name}?`,
  removeFrom: (agents) => `It comes out of ${agents}.`,
  removeConfirm: 'Remove',
  cancel: 'Cancel',
}

/** Adding an MCP server. */
interface AddServerDialogText {
  title: string
  name: string
  namePlaceholder: string
  how: string
  address: string
  command: string
  addressLabel: string
  commandLabel: string
  addressPlaceholder: string
  commandPlaceholder: string
  headers: string
  env: string
  addHeader: string
  addVariable: string
  pairName: string
  pairValue: string
  /** The name and value fields of a row, and its removal, for a screen reader. */
  pairNameOf: (at: number) => string
  pairValueOf: (at: number) => string
  removePair: (at: number) => string
  /** Examples, in an empty row's name and value: a header's, and a variable's. */
  headerNamePlaceholder: string
  headerValuePlaceholder: string
  variableNamePlaceholder: string
  variableValuePlaceholder: string
  secrets: string
  everyAgent: (agents: string) => string
  addTo: string
  writesInto: string
  add: string
  cancel: string
  needsName: string
  badName: string
  taken: (name: string) => string
  needsAddress: string
  badAddress: string
  needsCommand: string
  openQuote: string
  needsPairName: string
  badVariable: string
  badHeader: string
  twice: string
  needsAgent: string
}

const addServerDialog: AddServerDialogText = {
  title: 'Add an MCP server',
  name: 'Name',
  namePlaceholder: 'linear',
  how: 'How it runs',
  address: 'An address',
  command: 'A command',
  addressLabel: 'Address',
  commandLabel: 'Command',
  addressPlaceholder: 'https://mcp.example.com/mcp',
  commandPlaceholder: 'npx -y @scope/server',
  headers: 'Headers',
  env: 'Variables',
  addHeader: 'Add a header',
  addVariable: 'Add a variable',
  pairName: 'Name',
  pairValue: 'Value',
  pairNameOf: (at) => `Name ${number(at + 1)}`,
  pairValueOf: (at) => `Value ${number(at + 1)}`,
  removePair: (at) => `Remove row ${number(at + 1)}`,
  headerNamePlaceholder: 'Authorization',
  headerValuePlaceholder: 'Bearer ${TOKEN}',
  variableNamePlaceholder: 'API_KEY',
  variableValuePlaceholder: '${API_KEY}',
  secrets: 'Give a secret as ${VARIABLE}, so its value stays out of the files.',
  everyAgent: (agents) => `Every agent gets it: ${agents}.`,
  addTo: 'Add it to',
  writesInto: 'Althar writes it into each one pressed, in its own file.',
  add: 'Add',
  cancel: 'Cancel',
  needsName: 'Give it a name.',
  badName: 'Use letters, numbers, - and _.',
  taken: (name) => `There is a server named ${name} already.`,
  needsAddress: 'Give the address it is reached at.',
  badAddress: 'An address starts with https:// or http://.',
  needsCommand: 'Give the command that starts it.',
  openQuote: 'A quote isn’t closed.',
  needsPairName: 'Give it a name.',
  badVariable: 'Use letters, numbers and _, not starting with a number.',
  badHeader: 'A header’s name has no spaces or colons.',
  twice: 'This name is above already.',
  needsAgent: 'Press at least one agent.',
}

/** A skill, opened in place of the page. */
interface SkillSheetText {
  didntLoad: string
  frontIgnored: string
  from: string
  update: string
  agentsLabel: string
  /** For a screen reader, after an agent's name: whether it has the skill. */
  hasIt: string
  hasntIt: string
  remove: string
  removeTitle: (name: string) => string
  removeWhat: string
  removeConfirm: string
  cancel: string
}

const skillSheet: SkillSheetText = {
  didntLoad: 'Didn’t load',
  frontIgnored: 'Frontmatter ignored',
  from: 'From',
  update: 'Update',
  agentsLabel: 'Your agents',
  hasIt: 'has it',
  hasntIt: 'hasn’t it',
  remove: 'Remove…',
  removeTitle: (name) => `Remove ${name}?`,
  removeWhat: 'Its links come out of each agent’s folder. Add it from GitHub again to bring it back.',
  removeConfirm: 'Remove',
  cancel: 'Cancel',
}

/** Settings › Skills, as tiles. */
interface SkillTilesText {
  updateReady: string
  didntLoad: string
  frontIgnored: string
  add: string
  noneTitle: string
  noneLine: string
  same: string
  offTitle: string
  offWhat: (n: number) => string
  takeBack: string
  keepThem: string
  cancel: string
}

const skillTiles: SkillTilesText = {
  updateReady: 'Update ready',
  didntLoad: 'Didn’t load',
  frontIgnored: 'Frontmatter ignored',
  add: 'Add from GitHub',
  noneTitle: 'No skills yet',
  noneLine: 'Add one from GitHub, or put a folder with a SKILL.md in any of your agents’ skill folders.',
  same: 'Same skills everywhere',
  offTitle: 'Stop linking them everywhere?',
  offWhat: (n) =>
    n === 0
      ? 'It linked nothing.'
      : `It linked ${plural(n, { one: '1 skill', other: `${number(n)} skills` })} into your agents’ folders. The links can stay, or come out.`,
  takeBack: 'Take them out',
  keepThem: 'Leave them',
  cancel: 'Cancel',
}

interface AddSkillDialogText {
  title: string
}

const addSkillDialog: AddSkillDialogText = { title: 'Add a skill from GitHub' }

/** Looking in a GitHub repository for skills. */
interface SkillInstallText {
  label: string
  placeholder: string
  find: string
  finding: string
  choose: string
  review: string
  none: string
}

const skillInstall: SkillInstallText = {
  label: 'Install a skill from GitHub',
  placeholder: 'github.com/owner/repository, or a skill’s folder in it',
  find: 'Find skills',
  finding: 'Looking…',
  choose: 'Skills in it',
  review: 'Review',
  none: 'It has no folder with a SKILL.md.',
}

/** A skill read before it is installed. */
interface SkillReviewText {
  from: string
  license: string
  noLicense: string
  files: string
  /** A file's size: 512 B, 3.4 KB. */
  size: (bytes: number) => string
  script: string
  instructions: string
  changes: string
  /** A first install's files besides `SKILL.md`, each in full. */
  rest: string
  /** A file whose lines can't be shown: binary, or too long to compare. */
  unshown: string
  noted: string
  refused: string
  install: string
  update: string
  replace: (from: string) => string
  cancel: string
  change: Record<'added' | 'removed' | 'changed', string>
}

const skillReview: SkillReviewText = {
  from: 'From',
  license: 'Licence',
  noLicense: 'None given',
  files: 'Files',
  size: (bytes) => (bytes < 1024 ? `${bytes} B` : `${Math.round(bytes / 102.4) / 10} KB`),
  script: 'script: an agent may run it, Althar never does',
  instructions: 'What the agent is told',
  changes: 'What changes',
  rest: 'Its other files',
  unshown: 'Can’t be shown here: binary, or too long to compare. Read it on GitHub before installing.',
  noted: 'Look at these first',
  refused: 'It can’t be installed',
  install: 'Install',
  update: 'Update',
  replace: (from) => `Install in place of the one from ${from}`,
  cancel: 'Cancel',
  change: { added: 'new', removed: 'gone', changed: 'changed' },
}

/** What other tools left for a project, to bring in. */
interface OtherToolsText {
  heading: string
  all: string
  none: string
  /** The chevron's name: what's in a tool. */
  inside: (tool: string) => string
  lookInside: string
  /** Part of a tool picked. */
  someOf: (picked: number, of: number) => string
}

const otherTools: OtherToolsText = {
  heading: 'Found',
  all: 'All',
  none: 'None',
  inside: (tool) => `What’s in ${tool}`,
  lookInside: 'Look inside',
  someOf: (picked, of) => `${number(picked)} of ${number(of)}`,
}

export const toolsWords = {
  toolWords,
  serverTiles,
  serverSheet,
  addServerDialog,
  skillSheet,
  skillTiles,
  addSkillDialog,
  skillInstall,
  skillReview,
  otherTools,
}
