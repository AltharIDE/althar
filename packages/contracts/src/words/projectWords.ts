import { MESSAGE_FILES } from '../messages/files'
import { MESSAGE_IMAGES } from '../pictures/pictures'
import type { CodeOf } from '../versions/errorCodes'
import { firstThree } from './sentence'

/*
 * What a client says of the codes about a project and what goes into one: a folder, a clone, a repository put on a
 * host, a branch, a document, a table, a message's images and files, and a note (errorWords.ts says the rest). Each in the words
 * the runtime said before codes, which a client already released reads as its home's message.
 */

const MB = 1024 * 1024

/** Why a folder won't be a project's repository, by why, of the folder by its name. */
export const folderRefused = ({ why, folder, in: parent, count, names }: CodeOf<'FolderRefused'>): string | undefined => {
  switch (why) {
    case 'unreadable':
      return `Althar can’t read ${folder}. Give it access to the folder, then choose it again.`
    case 'too_wide':
      return `${folder} holds too much to be one project. Choose the folder its code is in.`
    case 'too_many':
      return `${folder} has ${count === undefined ? 'too many' : count.toLocaleString('en')} files, too many to start a repository with. Choose the folder its code is in.`
    case 'broken_repository':
      return `${folder} has a .git that git can’t read. Mend it, or choose another folder.`
    case 'repositories_inside':
      return names === undefined || names.length === 0
        ? `${folder} has git repositories inside it. Choose one of them instead.`
        : `${folder} has git repositories inside it: ${firstThree(names)}. Choose one of them, or the folder each is in.`
    case 'taken':
      return `There’s a folder named ${folder} in ${parent ?? ''} already, with something in it. Choose another place.`
    case 'unknown':
      return undefined
  }
}

/** Why a repository couldn't be cloned, by why. */
export const cloneRefused = ({ why, remote, host }: CodeOf<'CloneRefused'>): string | undefined => {
  switch (why) {
    case 'sso':
      return `${host} wants you signed in to its organization’s single sign-on before ${remote} can be cloned.`
    case 'not_found':
      return host === '' ? `${remote} isn’t a repository’s address.` : `${host} has no ${remote} that Althar can see.`
    case 'failed':
      return `${remote} couldn’t be cloned from ${host}.`
    case 'unknown':
      return undefined
  }
}

/** Why a project's repository couldn't be put on a host, by why. */
export const publishRefused = ({ why, remote, host = '' }: CodeOf<'PublishRefused'>): string | undefined => {
  switch (why) {
    case 'has_remote':
      return `Its repository is on ${remote} already.`
    case 'taken':
      return `There’s a ${remote} on ${host} already. Choose another name.`
    case 'push_failed':
      return `${remote} is made on ${host}, but pushing to it didn’t work. Try again.`
    case 'unknown':
      return undefined
  }
}

/** A new repository that can't be made where asked. */
export const repositoryRefused = ({ why, name, in: parent }: CodeOf<'RepositoryRefused'>): string | undefined =>
  why === 'taken'
    ? `There’s a folder named ${name ?? ''} in ${parent ?? ''} already. Choose another place, or rename the project.`
    : why === 'no_name'
      ? 'Name the project first: its repository is named after it.'
      : undefined

/** A task that doesn't say which of its project's repositories it changes, or names one it doesn't have. */
export const repositoriesNeeded = ({ unknown, choices }: CodeOf<'RepositoriesNeeded'>): string =>
  unknown.length > 0
    ? `The project has no repository called ${unknown.join(' or ')}. It has ${choices.join(', ')}.`
    : `Say which of the project's repositories the task changes: ${choices.join(', ')}.`

/** Why a project can't be changed so, by why. */
export const projectRefused = {
  no_name: 'Give the project a name.',
  last_repository: 'A project needs a repository. Add another first.',
  no_role: "That isn't a role a repository can have.",
  not_a_fork: "That repository isn't a fork.",
  no_upstream_access: "You can't push to the repository it was forked from yet. Its owners can give you access.",
  id_taken: "Couldn't make the project. Close the tab and start again.",
  bad_setup: 'Name each file from the repository’s root, inside it and not in .git, and give at most 20 commands.',
  unknown: undefined,
} as const satisfies Record<CodeOf<'ProjectRefused'>['why'], string | undefined>

/** Why a document isn't shown, by why. */
export const documentRefused = {
  not_markdown: 'Only markdown documents open here. Open the file in your editor.',
  outside: 'This file isn’t in the task’s worktree.',
  too_large: 'This document is too large to show here. Open it in your editor.',
  unknown: undefined,
} as const satisfies Record<CodeOf<'DocumentRefused'>['why'], string | undefined>

/** Why a CSV or TSV isn't shown as a table, by why; one that doesn't read as one, from the line it stops. */
export const tableRefused = ({ why, line }: CodeOf<'TableRefused'>): string | undefined => {
  switch (why) {
    case 'not_table':
      return 'Only CSV and TSV files show as a table. Open the file in your editor.'
    case 'outside':
      return 'This file isn’t in the task’s worktree.'
    case 'too_large':
      return 'This file is too large to show as a table. Open it in your editor.'
    case 'broken':
      return line === undefined
        ? 'This file doesn’t read as a table.'
        : `This file stops reading as a table at line ${line.toLocaleString('en')}.`
    case 'unknown':
      return undefined
  }
}

/** Why an image sent with a message isn't sent, by why, of the image by its name. */
const images = {
  unsupported: (name) => `${name} isn't a PNG, JPEG, GIF or WebP image.`,
  too_large: (name) => `${name} is over ${MESSAGE_IMAGES.bytes / MB} MB.`,
  too_many: () => `A message can carry at most ${MESSAGE_IMAGES.count} images.`,
  missing: (name) => `${name} isn't kept any more. Add it again.`,
  unkept: () => 'Images can’t be sent here.',
  unknown: () => undefined,
} as const satisfies Record<CodeOf<'ImageRefused'>['why'], (name: string) => string | undefined>

export const imageRefused = ({ why, name }: CodeOf<'ImageRefused'>): string | undefined =>
  images[why](name === undefined || name === '' ? 'An image' : name)

/** Why a file or folder sent with a message isn't sent, by why, of it by its name. */
const files = {
  too_large: (name) => `${name} is over ${MESSAGE_FILES.bytes / MB} MB.`,
  too_many_files: (name) => `${name} holds over ${MESSAGE_FILES.entries.toLocaleString('en')} files.`,
  too_many: () => `A message can carry at most ${MESSAGE_FILES.count} files and folders.`,
  too_much: () => `A message's files come to at most ${MESSAGE_FILES.total / MB} MB together.`,
  unreadable: (name) => `Althar couldn't read ${name}.`,
  missing: (name) => `${name} isn't there any more. Add it again.`,
  nowhere: () => "The task's folder isn't ready yet.",
  gone: () => 'The task’s worktree and branch are gone, so there is nowhere to put the file.',
  in_way: () => 'Something else is where the task’s folder goes. Move it away, then send the file again.',
  unknown: () => undefined,
} as const satisfies Record<CodeOf<'FileRefused'>['why'], (name: string) => string | undefined>

export const fileRefused = ({ why, name }: CodeOf<'FileRefused'>): string | undefined =>
  files[why](name === undefined || name === '' ? 'A file' : name)

/** Why a note isn't kept, by why: the workspace's limit, where it says it. */
export const noteRefused = ({ why, most }: CodeOf<'NoteRefused'>): string | undefined =>
  why === 'empty'
    ? 'A note needs some words.'
    : most === undefined
      ? undefined
      : why === 'long'
        ? `A note is at most ${most} characters.`
        : why === 'full'
          ? `A project keeps at most ${most} notes. Remove one first.`
          : undefined
