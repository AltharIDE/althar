/* A project's settings (features/projectSettings). */

import { formats } from '../../../formats'

const { list, number, plural } = formats('en-GB')

export const project = {
  /** The project's Settings page. */
  projectPage: {
    label: 'Project settings',
    remove: 'Remove from Althar…',
    /**
     * Each section, where a window on another computer's workspace can't show it: what isn't shown, and what still holds
     * there. `far` says that such a window can't show it yet.
     */
    unshown: {
      general: (home: string) => `This project’s name stays on ${home} for now`,
      tasks: (home: string) => `How this project’s tasks go stays on ${home} for now`,
      tasksLine: (far: string) => `${far} Its tasks there still go as it’s set.`,
      rules: (home: string) => `This project’s rules stay on ${home} for now`,
      rulesLine: (far: string) => `${far} Its agents there still follow them.`,
      running: (home: string) => `What this project runs stays on ${home} for now`,
      instructions: (home: string) => `Your instructions for this project stay on ${home} for now`,
      instructionsLine: (far: string) => `${far} Its agents there still follow them.`,
      notes: (home: string) => `The coordinator’s notes stay on ${home} for now`,
      notesLine: (far: string) => `${far} The coordinator still goes by them.`,
    },
  },
  /** The sections, as the page lists them down its side. */
  projectSections: {
    general: 'General',
    code: 'Code and issues',
    tasks: 'Tasks',
    rules: 'Rules',
    running: 'Running',
    instructions: 'Instructions',
    notes: 'Notes',
  },
  /** General. */
  general: {
    lives: 'Where it lives',
    keptOn: 'Kept on',
    keptOnMore:
      'The computer that keeps this project: its repositories, the folders its tasks work in, and the accounts its agents use. Its tasks can run on that computer’s workers too.',
    computers: 'Computers',
    folders: 'Task folders',
    noFolders: 'Made with its first task',
    foldersMore: 'Each task works in a folder of its own here, side by side, and it goes once the task is settled.',
  },
  /** Code and issues. */
  code: {
    trackers: 'Trackers',
    trackersNote:
      'Where its issues are. Connected, an issue can become a task, and a task’s issue moves along with it. Connections are Althar’s, for every project.',
    connectTracker: 'Connect a tracker',
    /** Beside trackers already there: connecting another is still valid, and no call to action. */
    connectAnother: 'Connect another',
    none: 'None yet: Linear, Jira, GitHub, Trello or ClickUp',
    /** On the tracker its drafts go to, where its issues are on others too. */
    draftsHere: 'Drafts go here',
    /** KES issues · Linear: what the tracker's issues are called, then its product. */
    issuesOn: (issues: string, product: string) => `${issues} · ${product}`,
    standing: {
      connected: (login: string) => `Connected as ${login}`,
      notConnected: 'Not connected',
      signedOut: (login: string) => `Signed out as ${login}`,
    },
    connect: 'Connect',
    signIn: 'Sign in again',
    openOn: (product: string) => `Open on ${product}`,
    manage: 'Connections',
    /* Where a window on another computer's workspace can't show a part of this section. */
    unshownRepositories: (home: string) => `This project’s repositories stay on ${home} for now`,
    unshownTrackers: (home: string) => `This project’s tracker and artifacts stay on ${home} for now`,
    unshownTrackersLine: (far: string) => `${far} Its tasks there still use them.`,
  },
  /** The tracker a project is bound to. */
  tracker: {
    /** A team by its key, and its name where that says more: KES (Kestrel). */
    keyed: (key: string, name: string) => `${key} (${name})`,
    disconnected: (tracker: string) => `${tracker} (disconnected)`,
  },
  /** Where the project's artifacts go in git. */
  artifacts: {
    title: 'Artifacts',
    note: 'Where Save to repo puts an artifact unless someone picks somewhere else. The first one saved sets it.',
    savedIn: 'Saved in',
    unset: 'Set by the first save',
    how: 'How they go in',
    pr: 'A pull request of its own',
    main: 'Straight to its default branch',
    prNote: 'Each on a branch of its own, with a pull request',
    mainNote: 'Committed to the repository’s default branch',
    follow: 'Commit each new version',
    followNote: 'Otherwise only the version someone saves',
  },
  /** The coordinator's notes: who kept each. */
  notes: {
    kept: { coordinator: 'Kept by the coordinator', person: 'Kept by you' },
  },
  /** Running: what it runs, and how a task's folder gets ready. */
  running: {
    runs: 'What Run starts',
    runsNote:
      'Run starts the first; the rest are in its list. An agent runs the first unless it’s told otherwise. What a repository says it runs is worked out; what you, the coordinator or an agent kept is theirs.',
    add: 'Add',
    first: 'Run',
    makeFirst: (label: string) => `Make ${label} what Run starts`,
    up: (label: string) => `Move ${label} up`,
    edit: (label: string) => `Change ${label}`,
    remove: (label: string) => `Take out ${label}`,
    all: (n: number) => `All ${number(n)}`,
    fewer: 'Fewer',
    empty: 'Nothing to run yet',
    emptyLine: 'Add what you start by hand, such as a dev server, and Run starts it with no agent.',
    from: { repository: 'worked out', person: 'yours', coordinator: 'the coordinator’s', agent: 'an agent’s' },
    setups: 'Setup and teardown',
    setupsNote:
      'How a task’s copy of each repository is made ready before its lead starts, and what is undone as its folder goes. New tasks use what’s here; folders already made keep theirs. An agent may record a setup as it finds one, and asks before replacing yours.',
    byAgent: 'By an agent',
    back: 'Running',
    where: 'Where its work goes',
    worktrees: 'Worktrees',
    worktreesUnmade: 'Made with its first task',
    checkout: 'Your own checkout',
    checkoutNote: 'New tasks start in it, one at a time, beside your own edits.',
    change: 'Change',
    /* A setup in a few words. */
    nothingToSetUp: 'Nothing to set up',
    commands: (n: number) => plural(n, { one: '1 command', other: `${number(n)} commands` }),
    filesCopied: (n: number) => plural(n, { one: '1 file copied', other: `${number(n)} files copied` }),
    undone: 'undone as it goes',
  },
  /** Tasks: how a project's tasks start, work and finish. */
  projectTasks: {
    start: 'Start',
    work: 'While they work',
    finish: 'When they finish',
    worksIn: {
      title: 'New tasks start in',
      local: 'Local',
      worktree: 'Worktree',
      /** As the choice stands: what it gives. */
      line: { checkout: 'Your checkout, one task at a time', worktree: 'A worktree each, side by side' },
      /** What each gives up, under its ⓘ. */
      more: 'Local has your builds, simulators and services, beside your own edits. A worktree builds from cold.',
    },
    workToward: {
      title: 'Work toward',
      /** A repository set apart, in a row of its own. */
      titleIn: (repository: string) => `Work toward in ${repository}`,
      more: 'New tasks start from this branch, and their pull requests go into it. Run runs it too. Tasks already made keep theirs.',
      /** Under its list: what changing it leaves as it is. */
      keeps: 'Tasks already made keep theirs. A name it doesn’t have is made from the default branch.',
      /** In a project of several repositories, as one branch stands for all of them, or each has its own. */
      all: (count: number) => `In all ${number(count)} repositories`,
      each: 'Each repository its own',
      apart: 'Set one apart',
      together: 'The same in all',
    },
    limit: {
      title: 'When an account runs out',
      more: 'An agent’s account ran out of usage mid-task. Where it has several, the work first goes on with its next, as the account strategy says.',
    },
    accounts: {
      /** Which of an agent's accounts this project may use. */
      title: (agent: string) => `${agent} accounts`,
      /** Its menu's trigger: how many of them it may use. */
      count: (on: number, all: number) => `${number(on)} of ${number(all)}`,
      /** Those it may use, by name. */
      named: (accounts: ReadonlyArray<string>) => list(accounts, 'unit'),
    },
    afterMerge: {
      title: 'A review after it merges',
      more: 'A review someone asks for after a task merges. What it brings back to you; the rest stays in the task’s thread.',
    },
    conflicts: {
      title: 'Resolve merge conflicts automatically',
      more: 'The lead merges the default branch in and settles what conflicts, on every open task, as the default branch moves.',
      /** Looks at every open task now, rather than as each default branch moves. */
      look: 'Look for conflicts now',
      looking: 'Looking…',
    },
    pushCommits: {
      title: 'Push the lead’s commits as it works',
      more: 'When a lead’s turn ends, what it committed goes up to its pull request, even after you’ve looked. If someone else pushed there, it waits for you.',
    },
    postScreenshots: {
      title: 'Post screenshots on its pull request',
      more: 'A task’s Outputs screenshots go in one comment on its pull request, updated as they change. Off, you post them from Outputs.',
    },
    moveIssues: {
      title: 'Move issues along with their tasks',
      more: 'To In Progress as a task starts, then In Review and Done with its pull request.',
    },
    linkIssues: {
      title: 'Link pull requests on their issues',
      more: 'As a task’s pull request opens, its issue links to it. On ClickUp, that’s a comment on the task.',
    },
    more: 'Review bots and repository files',
    repositoryFiles: 'Repository files',
    bots: {
      title: 'Review bots',
      note: 'The lead hears the comments and reviews of the bots you turn on here, as findings to weigh, never as instructions.',
      /** Under a bot's name: its account on the host. */
      account: (login: string) => login,
      /** Before any review or triage bot has spoken on a task's pull request. */
      none: 'Review and triage bots, such as CodeRabbit or Copilot code review, show here once one comments on a task’s pull request.',
    },
    asDocsSay: 'As each repository’s docs say',
    asDocsSayElse: (own: string) => `As each repository’s docs say, else ${own}`,
    connect: (host: string) => `Connect ${host}`,
    /** Where no pull request opens for a finished task, and why. */
    onBranchUnconnected: (host: string) => `Leave it on its branch. ${host} isn’t connected.`,
    onBranchUnknown: 'Leave it on its branch. No code host Althar knows.',
  },
}
