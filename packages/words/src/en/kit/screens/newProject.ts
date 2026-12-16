/* NewProject and ProjectRepositories: a project’s folders, as it is made and after. */

import { formats } from '../../../formats'

const { number } = formats('en-GB')

/** NewProject: a project before it is made. `on` is what this computer is called, and the chord that creates. */
interface NewProjectText {
  label: string
  name: string
  namePlaceholder: string
  nameNote: string
  colour: string
  madeOf: string
  folders: string
  noRemote: string
  leaveOut: (name: string) => string
  choose: string
  chooseNote: string
  /** Starts a project from nothing: a new git repository, named after it. */
  fresh: string
  /** Said of a new repository in its row, where a read one says its remote. */
  freshFact: string
  /** Before anything is added: where the folders will be. */
  zone: string
  /** Under it, what New repository makes: named after the project, by the folder its name makes, null before it is named. */
  freshNote: (folder: string | null) => string
  found: string
  foundLike: (name: string) => string
  add: string
  addLabel: (name: string) => string
  inProject: (project: string) => string
  more: (count: number) => string
  /** Over the repositories on connected hosts named like the project: the hosts, then its name. */
  hostedLike: (hosts: string, name: string) => string
  clone: string
  cloneLabel: (remote: string) => string
  /** Said in a row being cloned, where a read one says its remote. */
  cloning: (host: string) => string
  read: string
  connected: <T>(host: string, owners: T, account: string) => Array<T | string>
  unconnected: <T>(remote: T, host: string, changes: string) => Array<T | string>
  connect: (host: string) => string
  shared: <T>(name: T, project: string) => Array<T | string>
  create: (name: string) => string
  createUnnamed: string
  createKbd: string
  /** Said when Create is pressed without a name, or without a folder. */
  needsName: string
  needsFolder: string
  /** The same, where a new repository can be started here too. */
  needsFolderOrFresh: string
  comma: string
  hostNames: (names: readonly string[]) => string
}

export const newProject = (on: { this: string; createKbd: string }): NewProjectText => ({
  label: 'New project',
  name: 'Name',
  namePlaceholder: 'Name the project',
  nameNote: 'You can rename it later.',
  colour: 'Colour',
  madeOf: 'Made of',
  folders: 'Its folders',
  noRemote: 'no remote',
  leaveOut: (name) => `Leave out ${name}`,
  choose: 'Choose a folder…',
  chooseNote: 'or drop them here',
  fresh: 'New repository…',
  freshFact: 'new repository',
  zone: 'Drop a git repository here',
  freshNote: (folder) => `New repository makes an empty one named ${folder ?? 'after the project'}, in a folder you choose.`,
  found: `On ${on.this}`,
  foundLike: (name) => `On ${on.this}, named like ${name}`,
  add: 'Add',
  addLabel: (name) => `Add ${name}`,
  inProject: (project) => `in ${project}`,
  more: (count) => `${number(count)} more on ${on.this}`,
  hostedLike: (hosts, name) => `On ${hosts}, named like ${name}`,
  clone: 'Clone',
  cloneLabel: (remote) => `Clone ${remote}`,
  cloning: (host) => `cloning from ${host}…`,
  read: 'What Althar read',
  connected: (host, owners, account) => ['Code on ', host, ', ', owners, '. Connected as ', account, '.'],
  unconnected: (remote, host, changes) => [
    remote,
    ' is on ',
    host,
    ', which isn’t connected. Its tasks push their branch; connected, they open ',
    changes,
    '.',
  ],
  connect: (host) => `Connect ${host}`,
  shared: (name, project) => [name, ' is in ', project, ' too. Each project’s tasks work on it in worktrees of their own.'],
  create: (name) => `Create ${name}`,
  createUnnamed: 'Create project',
  createKbd: on.createKbd,
  needsName: 'Name the project first.',
  needsFolder: 'Add a folder first.',
  needsFolderOrFresh: 'Add a folder, or start a new repository.',
  /** Between the owners whose repositories a host’s are. */
  comma: ', ',
  /** The hosts named over their repositories. */
  hostNames: (names) => names.join(' and '),
})

/** ProjectRepositories: a project’s repositories, in its settings. */
interface ProjectRepositoriesText {
  title: string
  /** While a folder is held over them. */
  dropping: string
  add: string
  clone: string
  /** With none: how one gets here. */
  none: string
  /** With none, where one can be cloned too. */
  noneClone: string
}

export const projectRepositories: ProjectRepositoriesText = {
  title: 'Repositories',
  dropping: 'Let go to add it',
  add: 'Add a folder',
  clone: 'Clone',
  none: 'None yet: add the folder its code is in, or drop it here',
  noneClone: 'None yet: clone its repository, or add the folder its code is in',
}
