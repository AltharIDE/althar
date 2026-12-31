/*
 * Althar's own settings (features/settings, but for its agents and computers): what the Settings tab and the quick
 * settings say, and the Feature flags menu.
 */

import { formats } from '../../../formats'

const { list, number, plural } = formats('en-GB')

const capital = (words: string) => `${words.slice(0, 1).toUpperCase()}${words.slice(1)}`

/** What Althar's settings say, in the quick settings from the window's bar and on the Settings tab. */
const setting = {
  /** Under Remove, on a workspace over SSH that runs an older Althar, which lets no window but its own manage workers. */
  olderWorkspace: (home: string) => `${home} runs an older Althar: update it to remove its workers from here.`,
  /** Add a worker… asked before the workspace's workers could be read: what was read decides how one is added. */
  workersUnread: (home: string) => `Althar couldn’t read ${home}’s workers, so it can’t add one yet.`,
  workersAgain: 'Try again',
  workersCancel: 'Cancel',
  /** The gear at the end of the window's bar, which every screen has: Althar's, not a project's. */
  gear: 'Althar settings',
  /** The quick settings, as a screen reader names them. */
  quick: 'Quick settings',
  /** The Settings tab, and the way to it from the quick settings. */
  settings: 'Settings',
  all: 'All settings',
  agents: 'Agents',
  connecting: (where: string) => `Looking at the agents on ${where}…`,
  agentHere: (name: string, where: string) => `${name} isn’t on ${where}`,
  /** A switch of a whole agent the runtime didn't take: it is back as it was. */
  notTurned: (name: string, off: boolean) =>
    off ? `${name} couldn’t be turned off. Try again.` : `${name} couldn’t be turned on. Try again.`,
  version: (version: string) => `Althar ${version}`,
  /** Report a problem (DEV-61), in the quick settings' foot and About Althar. */
  report: 'Report a problem',
  /* About › Storage (DEV-147). */
  storage: {
    profile: 'Profile',
    logs: 'Logs',
    worktrees: 'Task folders',
    /** The button that opens a place, on a Mac, on Windows and on Linux. */
    // oxlint-disable-next-line althar/mac-only -- chosen only on a Mac (features/settings/setting/text.ts)
    showFinder: 'Show in Finder',
    showExplorer: 'Show in Explorer',
    showFiles: 'Show in Files',
  },
  on: 'On',
  off: 'Off',
  everyTask: 'Every task',
  conversations: 'Conversations',
  newProjects: 'New projects start with',
  newProjectsNote: 'Changing one here leaves the projects you have as they are.',
  pageBesideConversations: 'Pages beside conversations',
  dictation: 'Dictation',
  /* Pull requests' sections. */
  fromTeam: 'From your team',
  commits: 'Commits',
  reviews: 'Reviews',
  /* Work on this Mac's sections. */
  whileWork: 'While work runs',
  inBackground: 'Althar in the background',
  taskFolders: 'Task folders',
  /* The quick settings' cards. */
  awake: 'Keep awake',
  awakeOn: 'While work runs',
  notify: 'Notifications',
  notifyOn: 'When you’re away',
  sound: 'Sound',
  silent: 'Silent',
  systemSound: 'System sound',
  load: 'CPU and memory',
  loadOn: 'In the bar',
  /* Work on this computer. `device` is what this computer is called: this Mac. */
  awakeTitle: (device: string) => `Keep ${device} awake while work runs`,
  awakeNote: 'The display can still sleep.',
  /** How many agents work at once, each line naming the machine it's about: this Mac, or the workspace the window is on. */
  atOnce: (where: string) => ({
    note: (n: number, { count, memory, cores }: { count: number; memory: number; cores: number }) => {
      if (n === count) return `Default for ${where}’s ${number(memory)} GB and ${number(cores)} cores`
      if (n <= count) return 'Below the default'
      if (n <= count + 2) return 'Tests may slow down'
      return 'May run hot'
    },
    mark: ({ count }: { count: number }) => `${number(count)} · ${where}`,
    value: (n: number, { count }: { count: number }) => (n === count ? `${number(n)}, ${where}’s default` : number(n)),
  }),
  /** The load in the window's bar: this computer's, or the workspace's the window is on. */
  loadTitle: (where: string) => `Show how hard ${where} works`,
  atLoginTitle: 'Open Althar at login, in the background',
  atLoginNote: 'Off, automations run only while Althar is open.',
  /**
   * The command line's private socket (ADR-048): what else reaches it, and what none of it can do: answer for the person,
   * or let a phone, a computer or a worker in, or the relay.
   */
  commandLineTitle: 'Let the command line reach Althar',
  commandLineNote: 'So can anything else running as you, agents too. None of it can speak for you or let a device in.',
  pauseAllTitle: 'Pause all automations',
  pauseAllNote: 'Runs under way finish.',
  /* Tasks. */
  sendMidTurnTitle: 'When I send while an agent is working',
  /** `chord` is the keys that send the other way: ⌘↵. */
  sendMidTurnNote: (chord: string) => `Enter does this one; the other is a click or ${chord} away.`,
  sendMidTurnQueue: 'Queue it',
  sendMidTurnSteer: 'Steer the agent',
  /* Reviews and pull requests. */
  postTeamTitle: 'Post reviews of my team’s pull requests without asking',
  postTeamNote: 'Pull requests from outside the team still wait for you.',
  /** What "Run it" on code from outside the team does, as the person answers it ahead. */
  runOutsideTitle: 'When I say Run it on code from outside the team',
  runOutsideNote: 'It still runs only once you say Run it.',
  runOutsideAsk: 'Ask each time',
  runOutsideSafe: 'Run safely',
  runOutsideFull: 'Trust fully',
  coAuthorTitle: 'Althar as co-author',
  /** Who the person is on the commit co-author is shown on, without a GitHub account connected. */
  you: 'you',
  /** A commit to show the co-author line on, as GitHub would. */
  commit: {
    subject: 'Retry the checkout call with backoff',
    body: 'Wraps the upstream call in a jittered retry, three tries at most,\nand only for 502, 503 and timeouts.',
    when: 'committed 12 minutes ago',
  },
  reviewSealTitle: 'Review seal on pull requests',
  reviewSealNote: 'Which model reviewed the change before it opened, in how many passes, and what changed after.',
  /** The pull request that commit went up in, to show the seal on, as GitHub would. */
  pullRequest: {
    title: 'Retry the checkout call with backoff',
    text: 'The checkout call failed the whole order on one dropped connection. It now retries with jittered backoff, three tries at most, and only for 502, 503 and timeouts.',
  },
  /* Notifications. `where` is what of this computer keeps an app's count: the Dock; null where nothing is named. */
  badge: (where: string | null) => `Count them on ${where ?? 'the icon'}`,
  /** Whether Windows shows Althar's notifications, where the kit's words are the Mac's: Windows says only when it turns one down. */
  notifyWindows: {
    denied: 'Windows turned down Althar’s last notification.',
    unknown: 'Windows doesn’t say whether they’re on.',
    openSettings: 'Open Settings',
  },
  /** Send a test didn't reach the system. */
  testFailed: 'The test couldn’t be sent. Try again.',
  /* Appearance. */
  theme: 'Light or dark',
  themeLight: 'Light',
  themeDark: 'Dark',
  /** `computer` is what this computer is called, mid-sentence: your Mac. */
  themeSystem: (computer: string) => `Match ${computer}`,
  accent: 'Accent colour',
  accentAlthar: 'Althar’s',
  accentSystem: (computer: string) => `${capital(computer)}’s`,
  accentNone: (computer: string) => `${capital(computer)} doesn’t set an accent colour, so Althar keeps its own.`,
  accentIllegible: (computer: string) => `${capital(computer)}’s accent colour wouldn’t be readable here, so Althar keeps its own.`,
  icon: 'App icon',
  edge: 'In other apps',
  /** What In other apps is for, under its ⓘ. */
  edgeNote: 'Where what needs you, and what runs, shows while you work in another app.',
  examples: 'An example, until work is under way',
  /* The editor. */
  /* Dictation. */
  noDictation: 'Dictation isn’t available on this system.',
  dictationUnreadable: 'Dictation’s settings couldn’t be read.',
  tryAgain: 'Try again',
  removeFailed: 'The speech model couldn’t be removed. Try again.',
  /* What couldn't be kept. */
  failed: 'That couldn’t be kept. Try again.',
  agentToolsOff: 'This Althar doesn’t read your agents’ settings, so their MCP servers and skills aren’t listed.',
  /** Why the servers or skills couldn't be read, as the runtime said it: a workspace's, by its name, or else your agents'. */
  serversUnread: (home: string | undefined, why: string) =>
    home === undefined
      ? `Your agents’ MCP servers couldn’t be read: ${why.replace(/\.$/, '')}.`
      : `${home}’s MCP servers couldn’t be read: ${why.replace(/\.$/, '')}.`,
  skillsUnread: (home: string | undefined, why: string) =>
    home === undefined
      ? `Your skills couldn’t be read: ${why.replace(/\.$/, '')}.`
      : `${home}’s skills couldn’t be read: ${why.replace(/\.$/, '')}.`,
  /** A workspace's finished tasks keep their commits there. */
  keptOn: (home: string, n: number) =>
    plural(n, { one: `Its commit stays on its branch, on ${home}.`, other: `Its commits stay on its branch, on ${home}.` }),
  skillsOff: 'Skills aren’t set up in this copy of Althar, so each lead starts without them.',
  skillsFromFolder: 'A folder you imported',
  skillsCheck: 'Check for updates',
  skillsCurrent: 'Every skill from GitHub is up to date.',
  skillsUpdate: (id: string) => `Review the update to ${id}`,
  skillsUnchecked: (id: string, why: string) => `${id} couldn’t be checked: ${why}`,
  iconFailed: 'That icon couldn’t be kept. Try again.',
}

export const general = {
  setting,
  /** The Settings tab's sections, as it lists them down its side. */
  sections: {
    account: 'Your account',
    agents: 'Agents',
    'mcp-servers': 'MCP servers',
    skills: 'Skills',
    instructions: 'Instructions',
    'code-hosts': 'Code hosts and trackers',
    tasks: 'Tasks',
    'pull-requests': 'Pull requests',
    computers: 'Computers',
    /** `device` is what this computer is called: this Mac. */
    'this-mac': (device: string) => `Work on ${device}`,
    notifications: 'Notifications',
    appearance: 'Appearance',
    'editor-and-browser': 'Editor and browser',
    about: 'About Althar',
  },
  /** The person's instructions for every project, where the window's workspace doesn't show them here. */
  instructionsElsewhere: {
    title: (home: string) => `Your instructions for every project stay on ${home} for now`,
    /** `far` says that a window on another computer can't show them yet. */
    line: (far: string) => `${far} Its agents there still follow them.`,
  },
  /** Who changed a section's settings last, where an agent did. */
  changedBy: {
    who: (by: { readonly kind: string; readonly title: string | null }) =>
      by.kind === 'coordinator' ? 'The coordinator' : by.title === null ? 'A task’s lead' : `The lead of “${by.title}”`,
    /** `labels` are the settings changed, by their names; `when` is how long ago. */
    line: (who: string, labels: ReadonlyArray<string>, when: string) => `${who} changed ${list(labels)} ${when}.`,
    show: (count: number) => `Show all ${number(count)}`,
    hide: 'Hide',
  },
  /** Settings › Tasks › Presets. */
  presets: {
    title: 'Presets',
    builtIn: 'Built in',
    tuned: 'Tuned',
    edit: 'Edit',
    tune: 'Tune',
    reset: 'Reset',
    lead: 'Lead',
    reviewer: 'Reviewer',
    picked: 'Picked for each task',
    pickedNote: 'By your defaults and the coordinator’s choice, as for any task.',
    setOne: 'Choose a model',
    unset: 'Back to picked for each task',
    remove: 'Remove',
    save: 'Save',
    cancel: 'Cancel',
    none: 'Save one from any task’s menu, or keep the one the coordinator offers.',
    /** Under a preset kept to one project: that, then what the preset is. */
    keptToAbout: (project: string, about: string) => `Only in ${project}. ${about}`,
    name: 'Name',
    folder: 'Works in',
    checked: 'Checked by',
    end: 'Ends',
    shelf: 'Sits',
    brief: 'Brief',
    briefNote: 'A few lines its lead reads first.',
    team: (lead: string | null, reviewer: string | null) =>
      reviewer === null
        ? `Led by ${lead ?? 'the lead the coordinator picks'}. Change them on a task, then save it again.`
        : `Led by ${lead ?? 'the lead the coordinator picks'}, reviewed by ${reviewer}. Change them on a task, then save it again.`,
    onlyIn: (project: string) => `Only in ${project}`,
    onlyInNote: 'Kept to the project of the task it was saved from; off, it works in every project.',
    folders: { copy: 'A copy', worktree: 'A worktree', local: 'Local' },
    checks: { before: 'Before it ships', after: 'After it merges', none: 'Nobody' },
    ends: { project: 'As the project says', draft: 'Draft pull request', ready: 'Ready for review', none: 'Here' },
    shelves: { board: 'The board', scratch: 'Scratch' },
    /** Althar's built-in presets, by their id: what each is called wherever the app offers it. */
    builtIns: {
      chat: 'Chat',
      change: 'Change',
      smallChange: 'Small change',
      review: 'Review a PR',
      prototype: 'Prototype',
    },
    /**
     * What a preset holds, in a line: where it works, how it's checked, how it ends, and who leads and reviews it, each
     * model as people know it (Claude Opus 5.5). `device` is this computer as the app names it (this Mac).
     */
    about: (input: {
      readonly folder: 'copy' | 'worktree' | 'local'
      readonly checked: 'before' | 'after' | 'none'
      readonly end: 'project' | 'none' | 'here' | 'ready' | 'draft'
      readonly device: string
      readonly lead: string | null
      readonly effort: string | null
      readonly reviewer: string | null
      readonly reviewerEffort: string | null
    }) =>
      [
        input.folder === 'copy' ? 'a copy' : input.folder === 'local' ? 'Local' : 'a worktree',
        input.checked === 'none' ? 'no review' : input.checked === 'after' ? 'reviewed after it merges' : 'reviewed before it ships',
        {
          project: 'ends as the project says',
          none: 'ends here',
          here: `kept on ${input.device}, nothing pushed`,
          ready: 'a pull request ready for review',
          draft: 'a draft pull request',
        }[input.end],
        input.lead === null
          ? `the coordinator picks its lead${input.effort === null ? '' : `, at ${input.effort} effort`}`
          : `led by ${input.lead}${input.effort === null ? '' : ` at ${input.effort} effort`}`,
        ...(input.reviewer === null || input.checked === 'none'
          ? []
          : [`reviewed by ${input.reviewer}${input.reviewerEffort === null ? '' : ` at ${input.reviewerEffort} effort`}`]),
      ].join(', '),
  },
  /** Settings › Appearance. */
  appearance: {
    /** The row that chooses the language, shown once Althar has more than one. */
    language: 'Language',
    /** As the system is, whichever language that is. */
    languageSystem: 'Match the system',
    theme: 'Theme',
    // oxlint-disable-next-line althar/mac-only -- only a Mac offers the icons to choose from
    iconMore: 'How Althar shows in the Dock. Some are offered only for a season.',
  },
  /** The example the pictures of the edge of the screen show while nothing is under way. */
  edgeExample: {
    publish: 'Publish the SDK to npm',
    retry: 'Retry the checkout call',
    brief: 'halyard #212 · checks passed · +48 −6',
  },
  /** Settings › Editor and browser. */
  editor: {
    /** On another computer's workspace, whose files open here over SSH; `device` is this computer: this Mac. */
    onHome: (home: string, device: string) => ({
      none: `No editor here opens ${home}’s files`,
      noneLine: `${home}’s files open in VS Code, Cursor, Windsurf or Zed on ${device}, through the SSH this window reaches it by. Install one, and it shows here.`,
      note: `A task’s files and its folder on ${home} open in this editor, over SSH.`,
    }),
  },
  /** The Feature flags menu, in a build from source only. */
  featureFlags: {
    title: 'Feature flags',
    description: 'Work on main that isn’t released yet. Only a development build can turn one on; a release has each off.',
    failed: 'Althar couldn’t keep that flag. Try again.',
    flags: {
      accounts: {
        label: 'Accounts',
        note: 'Signing in to Althar on first run, Your account in Settings, and the runtime’s calls to Althar Cloud.',
      },
    },
  },
}
