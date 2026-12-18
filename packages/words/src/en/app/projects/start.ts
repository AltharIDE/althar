const startView = {
  removeAnyway: 'Remove anyway',
  staysHere: (name: string, here: string) => `${name} is only on ${here}.`,
  putOn: 'Put it on a host',
  pushTo: 'Push to…',
  newOn: (thing: string, host: string) => `A new ${thing} on ${host}`,
  /** Asks every agent again, after one couldn't be checked. */
  checkAgain: 'Check again',
  /** An agent signed in, on its row in the welcome. */
  signedIn: 'Signed in',
  /** Over another computer's workspace's welcome, an agent signing in there. */
  signInOn: (agent: string, home: string) => `Sign ${agent} in on ${home}`,
  /** The welcome, in this computer's words. */
  first: {
    agentsHere: (device: string) => `On ${device}`,
    agentsList: (device: string) => `Agents on ${device}`,
    awayTitle: (device: string) => `Not on ${device}`,
    awayLabel: (device: string) => `Agents not on ${device}`,
    find: (device: string) => `Find a repository on ${device}`,
    addTitle: 'Choose a folder…',
    addNote: 'or drop one here',
    missing: (device: string) => `Not installed on ${device}`,
  },
}

/** The first project, of the folders on this computer. */
const firstProject = {
  noCommits: 'no commits yet',
  added: 'added',
  emptyFolder: 'empty, git starts in it',
  noGit: 'no git yet, git starts in it',
  noRepository: (folder: string) => `There’s no git repository in ${folder}.`,
  notAFolder: (file: string) => `${file} isn’t a folder on this computer.`,
  nothingTicked: 'Tick a repository, or add a folder.',
  inside: (name: string, of: string) => `${name} is inside ${of}. Add ${of} instead.`,
  unopened: (name: string) => `Althar couldn’t open ${name}. Add it with Add a folder.`,
  notARepository: (name: string) => `${name} isn’t a git repository any more.`,
}

/** The welcome of a workspace with no projects. */
const workspaceWelcome = {
  signInUnchecked: 'Sign-in not checked',
  /** A code host connected, by the account it is connected with. */
  signedInAs: (login: string) => `as ${login}`,
  thisWorkspace: 'this workspace',
}

export const start = { startView, firstProject, workspaceWelcome }
