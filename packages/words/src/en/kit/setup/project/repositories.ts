/* A project's repositories: set up where it starts (ProjectSetup), cloned, picked, mapped, and what Althar writes in them. */

import { formats } from '../../../../formats'

const { list } = formats('en-GB')

/** ProjectSetup: where a project's code comes from, where it lives and where its issues go. */
interface ProjectSetupText {
  ways: string
  clone: string
  cloneFrom: (hosts: string) => string
  /** Where no host is offered: a clone by its address alone. */
  cloneAnywhere: string
  folder: string
  folderNote: string
  fresh: string
  freshNote: string
  find: string
  findUnconnected: string
  which: string
  all: string
  connect: string
  connectHost: string
  /** A Connect button as a screen reader names it: Connect, and what it connects. */
  connectNamed: (connect: string, name: string) => string
  like: string
  cloneRow: string
  add: string
  chosen: string
  /** A repository's row as a screen reader names it: what pressing it does, and the repository. */
  actOn: (act: string, repository: string) => string
  hereNote: (where: string) => string
  none: (typed: string) => string
  empty: string
  reading: string
  readFailed: (host: string) => string
  tryAgain: string
  archived: string
  /** A host's list is short of what its account has, by what limits it. */
  limited: (host: string, by: 'token' | 'app', owner: string | null) => string
  widen: (by: 'token' | 'app') => string
  privately: string
  drop: string
  choose: string
  change: string
  owner: string
  name: string
  visibility: string
  private: string
  public: string
  readingOwners: string
  /** A part of the setup that is done, for a screen reader. */
  done: string
}

/** `thisDevice` is this Mac, this PC. */
const projectSetup = (thisDevice: string): ProjectSetupText => ({
  ways: 'Where its code comes from',
  clone: 'Clone',
  cloneFrom: (hosts) => `From ${hosts}`,
  cloneAnywhere: 'From its address',
  folder: 'A folder',
  folderNote: `On ${thisDevice}`,
  fresh: 'Start empty',
  freshNote: 'A new repository',
  find: 'Find a repository, or paste its URL',
  findUnconnected: 'Paste a repository’s URL',
  which: 'Which host',
  all: 'All',
  connect: 'Connect',
  connectHost: 'Connect a host',
  connectNamed: (connect, name) => `${connect} ${name}`,
  like: 'Named like the project',
  cloneRow: 'Clone',
  add: 'Add',
  chosen: 'Chosen',
  actOn: (act, repository) => `${act} ${repository}`,
  hereNote: (where) => `At ${where}`,
  none: (typed) => `None match “${typed}”.`,
  empty: 'Nothing on these hosts yet.',
  reading: 'Reading your repositories…',
  readFailed: (host) => `${host}’s repositories couldn’t be read.`,
  tryAgain: 'Try again',
  archived: 'Archived',
  limited: (host, by, owner) =>
    by === 'app'
      ? `Only the repositories Althar’s ${host} app is installed on are listed.`
      : owner === null
        ? `Only the repositories your ${host} token was given are listed.`
        : `Your ${host} token reaches only what it was given of ${owner}’s repositories.`,
  widen: (by) => (by === 'app' ? 'Install it on more' : 'Give it more'),
  privately: 'Private',
  drop: 'Drop a folder here',
  choose: 'Choose a folder…',
  change: 'Change',
  owner: 'Owner',
  name: 'Name',
  visibility: 'Who can see it',
  private: 'Private',
  public: 'Public',
  readingOwners: 'Reading…',
  done: 'Done',
})

/** Hosts one of which to choose, in a line: GitHub, GitLab or Bitbucket. */
const projectSetupHosts = (names: readonly string[]) => list(names, 'disjunction')

/** RepositoryClone: a repository cloned into a project that has some already. */
interface RepositoryCloneText {
  title: string
  /** Beside Clone: the menu of where it lands. */
  where: string
  /** In it, over the place it lands now. */
  goesIn: string
  /** In it: another folder, through the system's picker. */
  elsewhere: string
  cancel: string
  clone: string
  add: string
  list?: Partial<ProjectSetupText>
}

const repositoryClone: RepositoryCloneText = {
  title: 'Clone a repository',
  where: 'Choose where it goes',
  goesIn: 'Clones go in',
  elsewhere: 'Another folder…',
  cancel: 'Cancel',
  clone: 'Clone',
  add: 'Add',
}

/** Which of the three permissions. */
type File = 'writeSkills' | 'writeOpenSpec' | 'pushProtected'

/** RepositoryFiles: skill and OpenSpec files in a project's repositories. */
interface RepositoryFilesText {
  /** What they are, above them. */
  line: string
  /** Each switch's name. The runtime's refused push names them as they are here, so they stay as they are. */
  title: Record<File, string>
  /** What each allows, under its name. */
  allows: Record<File, string>
  /** Where each stands, off and on. */
  off: Record<File, string>
  on: Record<File, string>
  /** In a line, for the module in the settings that opens out to them. */
  summary: (value: Readonly<Record<File, boolean>>) => string
}

/** The words, with the device named as the consumer names it: "this Mac"; "this computer" where it has no name of its own. */
const repositoryFiles = (device = 'this computer'): RepositoryFilesText => ({
  line: `Skill and OpenSpec files a task commits stay on ${device} unless you allow them here. Each choice is for this project only.`,
  title: {
    writeSkills: 'Write Althar-managed skills',
    writeOpenSpec: 'Write OpenSpec artifacts',
    pushProtected: 'Push skill/OpenSpec files',
  },
  allows: {
    writeSkills:
      'Skill files in the agents’ own folders (.claude/skills, .agents/skills, .opencode/skills) may be part of a task’s commits. Althar never puts them there itself; while this is off, a push with them is held back.',
    writeOpenSpec: 'Files in an openspec/ folder may be part of a task’s commits. While this is off, a push with them is held back.',
    pushProtected:
      'Those skill and OpenSpec files may be pushed with a task’s branch, each kind once its own switch above is on too. Neither of those allows pushing on its own.',
  },
  off: { writeSkills: 'Held back', writeOpenSpec: 'Held back', pushProtected: 'Blocked' },
  on: { writeSkills: 'In commits', writeOpenSpec: 'In commits', pushProtected: 'Allowed' },
  summary: (value) => {
    const named =
      value.writeSkills && value.writeOpenSpec
        ? 'Skills and OpenSpec'
        : value.writeSkills
          ? 'Skills'
          : value.writeOpenSpec
            ? 'OpenSpec'
            : null
    if (named === null) return `Kept on ${device}`
    return value.pushProtected ? `${named} in commits, pushed` : `${named} in commits, kept on ${device}`
  },
})

/** RepositoryMap: where a project's repositories are, and where their work goes. */
interface RepositoryMapText {
  /** The folders' list, for a screen reader. */
  here: string
  /** Where one is, when it isn't on this device. */
  elsewhere: string
  reading: string
  reach: {
    connected: (account: string | undefined) => string
    notConnected: string
    signInAgain: string
    unknown: string
  }
  /** On a host's card, and named for the host for a screen reader. */
  connect: string
  connectLabel: (host: string) => string
  signInAgain: string
  signInAgainLabel: (host: string) => string
  /** Where a repository's work goes, said on its card for a screen reader, as the wires draw it. */
  goes: (path: string, host: string) => string
  forkGoes: (fork: string, pullRequests: string, host: string) => string
  staysHere: string
}

/** `thisDevice` is this Mac, this PC. */
const repositoryMap = (thisDevice: string): RepositoryMapText => ({
  here: `On ${thisDevice}`,
  elsewhere: `Not on ${thisDevice}`,
  reading: 'Reading…',
  reach: {
    connected: (account) => (account === undefined ? 'Connected' : `Connected as ${account}`),
    notConnected: 'Not connected',
    signInAgain: 'Its sign-in stopped working',
    unknown: 'Not a host Althar connects to',
  },
  connect: 'Connect',
  connectLabel: (host) => `Connect ${host}`,
  signInAgain: 'Sign in again',
  signInAgainLabel: (host) => `Sign in to ${host} again`,
  goes: (path, host) => `Its work goes to ${path} on ${host}.`,
  forkGoes: (fork, pullRequests, host) => `It pushes to ${fork} on ${host}, and its pull requests open on ${pullRequests}.`,
  staysHere: `Its work stays on ${thisDevice}.`,
})

/** RepositoryPick: a project's repositories, picked. */
interface RepositoryPickText {
  /** What the list is, for a screen reader. */
  label: string
  searching: string
  none: string
  /** The field that finds one, its name and what it shows while empty. */
  find: string
  /** None found by what was typed. */
  noMatch: (typed: string) => string
  add: { title: string; note: string; kbd: string }
}

/** `thisDevice` is this Mac, this PC; `chord` is the keys that choose a folder, ⌘N. */
const repositoryPick = (thisDevice: string, chord: string): RepositoryPickText => ({
  label: 'Repositories for the project',
  searching: 'Looking…',
  none: 'None found in the usual places.',
  find: `Find a repository on ${thisDevice}`,
  noMatch: (typed) => `None match “${typed}”.`,
  add: { title: 'Choose a folder…', note: 'or drop one here', kbd: chord },
})

export const repositories = { projectSetup, projectSetupHosts, repositoryClone, repositoryFiles, repositoryMap, repositoryPick }
