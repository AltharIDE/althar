import { words } from '@althar/words'

import { MESSAGE_FILES } from '../messages/files'
import { MESSAGE_IMAGES } from '../pictures/pictures'
import type { CodeOf } from '../versions/errorCodes'

/*
 * What a client says of the codes about a project and what goes into one that carry facts into their words: a folder,
 * a clone, a repository put on a host, a table, a message's images and files, and a note (errorWords.ts says the
 * rest). Each in the words the runtime said before codes, which a client already released reads as its home's message.
 */

const MB = 1024 * 1024

/** Why a folder won't be a project's repository, by why, of the folder by its name. */
export const folderRefused = (code: CodeOf<'FolderRefused'>): string | undefined => words.errors.project.folderRefused[code.why](code)

/** Why a repository couldn't be cloned, by why. */
export const cloneRefused = ({ why, remote, host }: CodeOf<'CloneRefused'>): string | undefined =>
  words.errors.project.cloneRefused[why]({ remote, host })

/** Why a project's repository couldn't be put on a host, by why. */
export const publishRefused = ({ why, remote, host = '' }: CodeOf<'PublishRefused'>): string | undefined =>
  words.errors.project.publishRefused[why]({ remote, host })

/** A new repository that can't be made where asked. */
export const repositoryRefused = ({ why, name, in: parent }: CodeOf<'RepositoryRefused'>): string | undefined => {
  const said = words.errors.project.repositoryRefused
  return why === 'taken' ? said.taken(name ?? '', parent ?? '') : why === 'no_name' ? said.no_name : undefined
}

/** A task that doesn't say which of its project's repositories it changes, or names one it doesn't have. */
export const repositoriesNeeded = ({ unknown, choices }: CodeOf<'RepositoriesNeeded'>): string => {
  const said = words.errors.project.repositoriesNeeded
  return unknown.length > 0 ? said.noSuch(unknown, choices) : said.which(choices)
}

/** Why a CSV or TSV isn't shown as a table, by why; one that doesn't read as one, from the line it stops. */
export const tableRefused = ({ why, line }: CodeOf<'TableRefused'>): string | undefined => {
  const said = words.errors.project.tableRefused
  return why === 'broken' ? said.broken(line) : said[why]
}

/** Why an image sent with a message isn't sent, by why, of the image by its name. */
export const imageRefused = ({ why, name }: CodeOf<'ImageRefused'>): string | undefined =>
  words.errors.project.imageRefused[why]({ name, mb: MESSAGE_IMAGES.bytes / MB, count: MESSAGE_IMAGES.count })

/** Why a file or folder sent with a message isn't sent, by why, of it by its name. */
export const fileRefused = ({ why, name }: CodeOf<'FileRefused'>): string | undefined =>
  words.errors.project.fileRefused[why]({
    name,
    mb: MESSAGE_FILES.bytes / MB,
    entries: MESSAGE_FILES.entries,
    count: MESSAGE_FILES.count,
    total: MESSAGE_FILES.total / MB,
  })

/** Why a note isn't kept, by why: the workspace's limit, where it says it. */
export const noteRefused = ({ why, most }: CodeOf<'NoteRefused'>): string | undefined => {
  const said = words.errors.project.noteRefused
  return why === 'empty' ? said.empty : most === undefined || why === 'unknown' ? undefined : said[why](most)
}
