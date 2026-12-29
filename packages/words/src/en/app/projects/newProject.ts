/* Making a project (features/newProject). */

import { formats } from '../../../formats'

const { list, number } = formats('en-GB')

/** Where the project’s code lives and its issues are (features/newProject/SetupSide.tsx). */
const setupSide = {
  code: 'Where its code lives',
  issues: 'Issues',
  here: (home: string) => `Only on ${home}`,
  hereNote: 'Finished work merges into main here',
  newOn: (thing: string, host: string) => `A new ${thing} on ${host}`,
  thenNew: (thing: string) => `Then a new ${thing} there`,
  none: 'None for now',
  noneNote: 'Link a tracker any time in its settings',
  orOthers: (names: readonly string[]) => (names.length === 0 ? '' : `Or ${names.join(', or ')}`),
  team: 'Where on it',
  readingTeams: 'Reading…',
  tryAgain: 'Try again',
  ownersFailed: (host: string) => `Where it can go on ${host} couldn’t be read.`,
  back: 'Back',
  into: (where: string) => `Into ${where}`,
  chooseWhere: 'Choose where it goes',
  change: 'Change',
  cloneWhere: 'Where it’s cloned to',
  folder: {
    empty: 'Empty. Git starts in it on main, with a first commit.',
    none: 'No git yet. It starts on main, with what’s in it as the first commit.',
    unborn: 'Git, with no commits yet. What’s in it becomes the first, on its branch.',
    ready: (remote: string | null) => (remote === null ? 'Git, with no remote: finished work merges here.' : null),
    project: (name: string) => `It’s ${name} already.`,
    back: (name: string) => `${name} was removed from Althar. It comes back as it was, with its own name, colour and settings.`,
    open: (name: string) => `Open ${name}`,
  },
  fresh: 'A new repository, on main',
  nameFirst: 'Name it first',
  chooseFresh: 'Choose where it goes…',
  /** On another computer's workspace, where it goes is the workspace's usual place. */
  freshOn: (home: string) => `Start it on ${home}`,
  connect: 'Connect',
  connectTracker: 'Connect a tracker',
  add: 'Add a folder…',
  remove: (name: string) => `Leave out ${name}`,
  /** What a screen reader hears of the button that changes where it’s cloned to. */
  changeCloneWhere: 'Change: Where it’s cloned to',
  /** A folder’s button where there are several: it leaves this one out. */
  leaveOut: 'Leave out',
  /** Under the way of taking a folder, on another computer’s workspace. */
  folderNote: (home: string) => `On ${home}`,
  /** Where a host’s issues are: the repository or group. */
  issuesOn: (where: string) => `On ${where}`,
}

/** The new project screen (features/newProject/NewProjectView.tsx). */
const newProjectView = {
  /** The kit's words, with the workspace's name and this computer's keys. */
  page: (home: string, createKbd: string) => ({
    found: `On ${home}`,
    foundLike: (name: string) => `On ${home}, named like ${name}`,
    more: (count: number) => `${number(count)} more on ${home}`,
    createKbd,
    needsFolder: 'Choose where its code comes from first.',
  }),
  access: 'Open Privacy & Security',
  chooseAnother: 'Choose another folder',
  /** The repositories another computer's workspace found, to pick from. */
  onHome: (home: string) => ({
    label: `Repositories on ${home}`,
    find: `Find a repository on ${home}`,
    none: `None found where code is usually kept on ${home}.`,
  }),
  lookFailed: (home: string) => `Couldn’t look on ${home} just now.`,
  lookAgain: 'Look again',
  open: (name: string) => `Open ${name}`,
  /** Create, where the folders chosen were a project removed from Althar: it comes back, whatever the tab named it. */
  bringBack: (name: string) => `Bring back ${name}`,
  signIn: 'Sign in',
}

/** Why a folder, a repository or a workspace couldn’t be taken (features/newProject/draft.ts). */
const draft = {
  insideRepository: (name: string) => `That’s a folder inside ${name}. Add ${name} itself.`,
  notAFolder: (name: string) => `${name} isn’t a folder on this computer.`,
  couldntOpen: (name: string) => `Althar couldn’t open ${name}. Choose it with Choose a folder.`,
  alreadyProject: (folder: string, project: string) => `${folder} is ${project} already.`,
  nameIt: 'Give it a name.',
  ownersUnread: 'Where it can go couldn’t be read. Try again.',
  nowhere: 'There’s nowhere it can be made with this account.',
}

/** What a new project will do with a folder or a repository, one of the things its foot line lists. */
type Doing =
  | { readonly kind: 'clones'; readonly remotes: ReadonlyArray<string> }
  | { readonly kind: 'startsGit' | 'firstCommit' | 'newRepository' }
  | { readonly kind: 'putsOn'; readonly host: string }

const itsHost = 'its host'

const doing = (one: Doing): string => {
  switch (one.kind) {
    case 'clones':
      return `clones ${list(one.remotes)}`
    case 'startsGit':
      return 'starts git in it'
    case 'firstCommit':
      return 'makes its first commit'
    case 'newRepository':
      return 'makes a new repository'
    case 'putsOn':
      return `puts it on ${one.host}`
  }
}

/** Where a new project’s code lives, and what Create will do, as its setup says them (features/newProject/useSetup.ts). */
const setup = {
  githubIssues: 'GitHub Issues',
  gitlabIssues: 'GitLab issues',
  onClonedHost: 'On the host it’s cloned from.',
  /** Cloned from one host: the repositories, and what a change is called there. */
  onHost: (host: string, remotes: ReadonlyArray<string>, changes: string) =>
    `On ${host}, at ${list(remotes)}. Tasks open ${changes} there.`,
  /** Cloned from several. */
  atHosts: (remotes: ReadonlyArray<{ readonly remote: string; readonly host: string }>) =>
    `At ${list(remotes.map((one) => `${one.remote} on ${one.host}`))}.`,
  at: (remote: string) => `At ${remote}.`,
  onRemote: (host: string, path: string) => `On ${host}, at ${path}.`,
  /* While it is being created. */
  cloning: (remote: string) => `Cloning ${remote}…`,
  makingRepository: 'Making its repository…',
  startingGit: 'Starting git…',
  readingFolders: 'Reading its folders…',
  /** Publishing: whose and what, on which host, where it has a name. */
  publishing: (path: string, host: string | undefined) => `Making ${path} on ${host ?? itsHost}…`,
  readingOwners: 'Reading where it can go…',
  opening: (name: string) => `Opening ${name}…`,
  bringingBack: (name: string) => `Bringing back ${name}…`,
  /** The host a new repository goes on, where it has no name. */
  putsOn: (host: string | undefined): Doing => ({ kind: 'putsOn', host: host ?? itsHost }),
  /** What Create will do, and where the code stays when it goes nowhere. */
  create: (things: ReadonlyArray<Doing>, staysOn: string | null) =>
    `Create ${list(things.map(doing))}.${staysOn === null ? '' : ` Its code stays on ${staysOn}.`}`,
}

export const newProject = { setupSide, newProjectView, draft, setup }
