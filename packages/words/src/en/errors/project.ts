/* What is refused of a project: folders, repositories, documents, files (contracts’ words/projectWords.ts). */

import { formats } from '../../formats'

const { number } = formats('en-GB')

/** Three names at most, the rest counted: a, b, c and 2 more. */
const firstThree = (names: ReadonlyArray<string>) =>
  `${names.slice(0, 3).join(', ')}${names.length > 3 ? ` and ${names.length - 3} more` : ''}`

/** A folder that won't be a project's repository. */
interface Folder {
  readonly folder: string
  /** The folder it would go in. */
  readonly in?: string | undefined
  /** The files it has, where counted. */
  readonly count?: number | undefined
  /** The repositories found inside it. */
  readonly names?: ReadonlyArray<string> | undefined
}

/** A repository on a code host: `remote` as it is named there, `host` the host. */
interface Remote {
  readonly remote: string
  readonly host: string
}

/** An image sent with a message, and the limits on images. */
interface Image {
  readonly name?: string | undefined
  /** The most one image may be, in MB. */
  readonly mb: number
  /** The most images a message carries. */
  readonly count: number
}

/** A file or folder sent with a message, and the limits on them. */
interface Sent {
  readonly name?: string | undefined
  /** The most one file may be, in MB. */
  readonly mb: number
  /** The most files a folder may hold. */
  readonly entries: number
  /** The most files and folders a message carries. */
  readonly count: number
  /** The most a message's files come to, in MB. */
  readonly total: number
}

const image = (name: string | undefined) => (name === undefined || name === '' ? 'An image' : name)
const file = (name: string | undefined) => (name === undefined || name === '' ? 'A file' : name)

export const project = {
  /** Why a folder won't be a project's repository, by why, of the folder by its name. */
  folderRefused: {
    unreadable: ({ folder }: Folder) => `Althar can’t read ${folder}. Give it access to the folder, then choose it again.`,
    too_wide: ({ folder }: Folder) => `${folder} holds too much to be one project. Choose the folder its code is in.`,
    too_many: ({ folder, count }: Folder) =>
      `${folder} has ${count === undefined ? 'too many' : number(count)} files, too many to start a repository with. Choose the folder its code is in.`,
    broken_repository: ({ folder }: Folder) => `${folder} has a .git that git can’t read. Mend it, or choose another folder.`,
    repositories_inside: ({ folder, names }: Folder) =>
      names === undefined || names.length === 0
        ? `${folder} has git repositories inside it. Choose one of them instead.`
        : `${folder} has git repositories inside it: ${firstThree(names)}. Choose one of them, or the folder each is in.`,
    taken: ({ folder, in: parent }: Folder) =>
      `There’s a folder named ${folder} in ${parent ?? ''} already, with something in it. Choose another place.`,
    unknown: () => undefined,
  },

  /** Why a repository couldn't be cloned, by why. */
  cloneRefused: {
    sso: ({ remote, host }: Remote) => `${host} wants you signed in to its organization’s single sign-on before ${remote} can be cloned.`,
    not_found: ({ remote, host }: Remote) =>
      host === '' ? `${remote} isn’t a repository’s address.` : `${host} has no ${remote} that Althar can see.`,
    unreachable: ({ remote, host }: Remote) =>
      host === ''
        ? `Althar couldn’t connect to clone ${remote}. Check your connection, then try again.`
        : `Althar couldn’t reach ${host} to clone ${remote}. Check your connection, then try again.`,
    failed: ({ remote, host }: Remote) => `${remote} couldn’t be cloned from ${host}.`,
    unknown: () => undefined,
  },

  /** The computer the work is on has no git, by its system: how to get it there. An app open on Windows doesn't see what was installed since. */
  gitMissing: {
    macos: 'Althar needs git, which isn’t installed. Run xcode-select --install in a terminal, then try again.',
    windows: 'Althar needs git, which isn’t installed. Get it from git-scm.com/downloads/win, then start Althar again.',
    linux: 'Althar needs git, which isn’t installed. Install it as git-scm.com/downloads/linux says for your system, then try again.',
    unknown: undefined,
  },

  /** Why a project's repository couldn't be put on a host, by why. */
  publishRefused: {
    has_remote: ({ remote }: Remote) => `Its repository is on ${remote} already.`,
    taken: ({ remote, host }: Remote) => `There’s a ${remote} on ${host} already. Choose another name.`,
    push_failed: ({ remote, host }: Remote) => `${remote} is made on ${host}, but pushing to it didn’t work. Try again.`,
    unknown: () => undefined,
  },

  /** A new repository that can't be made where asked. */
  repositoryRefused: {
    taken: (name: string, parent: string) =>
      `There’s a folder named ${name} in ${parent} already. Choose another place, or rename the project.`,
    no_name: 'Name the project first: its repository is named after it.',
  },

  /** A task that doesn't say which of its project's repositories it changes, or names one it doesn't have. */
  repositoriesNeeded: {
    noSuch: (unknown: ReadonlyArray<string>, choices: ReadonlyArray<string>) =>
      `The project has no repository called ${unknown.join(' or ')}. It has ${choices.join(', ')}.`,
    which: (choices: ReadonlyArray<string>) => `Say which of the project's repositories the task changes: ${choices.join(', ')}.`,
  },

  /** Why a project can't be changed so, by why. */
  projectRefused: {
    no_name: 'Give the project a name.',
    last_repository: 'A project needs a repository. Add another first.',
    no_role: "That isn't a role a repository can have.",
    not_a_fork: "That repository isn't a fork.",
    no_upstream_access: "You can't push to the repository it was forked from yet. Its owners can give you access.",
    id_taken: "Couldn't make the project. Close the tab and start again.",
    bad_setup: 'Name each file from the repository’s root, inside it and not in .git, and give at most 20 commands.',
    unknown: undefined,
  },

  /** Why a document isn't shown, by why. */
  documentRefused: {
    not_markdown: 'Only markdown documents open here. Open the file in your editor.',
    outside: 'This file isn’t in the task’s worktree.',
    too_large: 'This document is too large to show here. Open it in your editor.',
    unknown: undefined,
  },

  /** Why a CSV or TSV isn't shown as a table, by why; one that doesn't read as one, from the line it stops. */
  tableRefused: {
    not_table: 'Only CSV and TSV files show as a table. Open the file in your editor.',
    outside: 'This file isn’t in the task’s worktree.',
    too_large: 'This file is too large to show as a table. Open it in your editor.',
    broken: (line: number | undefined) =>
      line === undefined ? 'This file doesn’t read as a table.' : `This file stops reading as a table at line ${number(line)}.`,
    unknown: undefined,
  },

  /** Why an image sent with a message isn't sent, by why, of the image by its name. */
  imageRefused: {
    unsupported: ({ name }: Image) => `${image(name)} isn't a PNG, JPEG, GIF or WebP image.`,
    too_large: ({ name, mb }: Image) => `${image(name)} is over ${mb} MB.`,
    too_many: ({ count }: Image) => `A message can carry at most ${count} images.`,
    missing: ({ name }: Image) => `${image(name)} isn't kept any more. Add it again.`,
    unkept: () => 'Images can’t be sent here.',
    unknown: () => undefined,
  },

  /** Why a file or folder sent with a message isn't sent, by why, of it by its name. */
  fileRefused: {
    too_large: ({ name, mb }: Sent) => `${file(name)} is over ${mb} MB.`,
    too_many_files: ({ name, entries }: Sent) => `${file(name)} holds over ${number(entries)} files.`,
    too_many: ({ count }: Sent) => `A message can carry at most ${count} files and folders.`,
    too_much: ({ total }: Sent) => `A message's files come to at most ${total} MB together.`,
    unreadable: ({ name }: Sent) => `Althar couldn't read ${file(name)}.`,
    missing: ({ name }: Sent) => `${file(name)} isn't there any more. Add it again.`,
    nowhere: () => "The task's folder isn't ready yet.",
    gone: () => 'The task’s worktree and branch are gone, so there is nowhere to put the file.',
    in_way: () => 'Something else is where the task’s folder goes. Move it away, then send the file again.',
    unknown: () => undefined,
  },

  /** Why a note isn't kept, by why: the workspace's limit, where it says it. */
  noteRefused: {
    empty: 'A note needs some words.',
    long: (most: number) => `A note is at most ${most} characters.`,
    full: (most: number) => `A project keeps at most ${most} notes. Remove one first.`,
  },

  /**
   * What is wrong with a pattern a project names branches and titles by (contracts’ projects/names.ts). `places` are the
   * placeholders it may use, such as `{key}`, and `name` one of them without its braces.
   */
  pattern: {
    unknownPlace: (name: string, places: ReadonlyArray<string>) =>
      `{${name}} isn't something Althar can fill. Use ${places.join(' and ')}.`,
    braces: (places: ReadonlyArray<string>) => `Braces go round a placeholder only: ${places.join(' and ')}.`,
    needs: (name: string) => `It needs {${name}}, so each task's is its own.`,
    gitRefuses: 'Git doesn’t allow that branch name. Avoid spaces, “..” and ~ ^ : ? * [ \\. No part can end in “.lock”.',
  },
}
