import { words } from '@althar/words'

import type { CodeOf } from '../versions/errorCodes'
import { planUnfitWords, workerModelWords, workerUnfitWords } from '../workers/workerPlacement'

/*
 * What a client says of the codes about a task's work: its changes and presets, skills and MCP servers, undoing a
 * turn, a branch, screenshots, attaching and reviewing a pull request, running the project, and where a task runs
 * (errorWords.ts says the review after a merge). Each in the words the runtime said before codes; what only the workspace
 * has (its computer's name, and what a worker, a fetch or the merge line said) it says, and a client by its message.
 */

export const presetRefused = ({ why, name = '' }: CodeOf<'PresetRefused'>): string | undefined => {
  const said = words.errors.work.presetRefused
  return why === 'nothing_kept' ? said.nothing_kept : why === 'name_taken' ? said.name_taken(name) : undefined
}

export const changeRefused = (code: CodeOf<'ChangeRefused'>): string | undefined => {
  const { name = '', repository = '', repositories = [], branch = '' } = code
  if (code.why === 'worker_repositories')
    return code.count === undefined || code.most === undefined
      ? undefined
      : words.errors.work.repositories(undefined, code.count, code.most)
  return words.errors.work.changeRefused[code.why]({ name, repository, repositories, branch })
}

export const skillRefused = ({ why, source = '' }: CodeOf<'SkillRefused'>): string | undefined => {
  const said = words.errors.work.skillRefused
  return why === 'off' ? said.off : why === 'not_github' ? said.not_github(source) : undefined
}

export const serverRefused = ({ why, name = '', agents = [] }: CodeOf<'ServerRefused'>): string | undefined =>
  words.errors.work.serverRefused[why]({ name, agents })

export const undoRefusedWords = ({ why, files }: CodeOf<'UndoRefused'>): string | undefined => {
  const said = words.errors.work.undoRefused[why]
  return said === undefined ? undefined : words.errors.work.undoFiles(said, files)
}

export const branchRefused = ({ why, repository = '', branch = '', where = '', said = '' }: CodeOf<'BranchRefused'>): string | undefined =>
  words.errors.work.branchRefused[why]({ repository, branch, where, said })

export const screenshotsRefused = ({ why, caption = '', service = '', noun = '' }: CodeOf<'ScreenshotsRefused'>): string | undefined => {
  const said = words.errors.work.screenshotsRefused
  switch (why) {
    case 'unkept':
      return said.unkept(caption)
    case 'no_pictures':
      return said.no_pictures(service, noun)
    default:
      return said[why]
  }
}

export const attachRefused = (code: CodeOf<'AttachRefused'>): string | undefined => {
  const { name = '', state = '', branch = '', path = '', pushes = '', task = '', files = [], repositories = [], said = '' } = code
  return words.errors.work.attachRefused[code.why]({
    name,
    state,
    branch,
    path,
    pushes,
    task,
    files: words.errors.general.fiveOf(files),
    repositories,
    said,
  })
}

export const reviewRefused = (code: CodeOf<'ReviewRefused'>): string | undefined => {
  const { name = '', state = '', path = '', repositories = [], said = '' } = code
  return words.errors.work.reviewRefused[code.why]({ name, state, path, repositories, said })
}

/** Why it can't run as asked; what names the workspace's computer, and what a worker or a fetch said, the workspace says. */
export const launchRefused = (code: CodeOf<'LaunchRefused'>): string | undefined => {
  const { repository = '', repositories = [], runnable = '', worker = '', on, port } = code
  const said = words.errors.work.launchRefused
  switch (code.why) {
    case 'preview_unreached':
      return port === undefined ? undefined : said.preview_unreached(port)
    case 'project_not_here':
    case 'repository_not_here':
    case 'none_to_keep':
    case 'none_to_run_in':
    case 'worker_refused':
    case 'worker_said':
    case 'unfetched':
    case 'unknown':
      return undefined
    default:
      return said[code.why]({ repository, repositories, inTask: code.task === true, runnable, worker, on })
  }
}

/** Where a task runs that can't be as asked, by why: as a worker's check or the task's plan says it, by the worker's name. */
export const placementRefused = (code: CodeOf<'PlacementRefused'>): string | undefined => {
  const { name = words.errors.work.thatWorker, count = 0, most = 1, workspace } = code
  const said = words.errors.work.placementRefused
  switch (code.why) {
    case 'aside':
    case 'none_free':
    case 'started':
    case 'not_under_way':
      return said[code.why]
    case 'not_brought_back':
      return said.not_brought_back(name)
    // Connected, its work there is the task's newest: never left behind, so the task stays with it until it comes back.
    case 'kept_there':
      return said.kept_there(name, code.problem)
    case 'on_worker':
      return said.on_worker(name, workspace ?? words.errors.work.theWorkspace)
    case 'update_workspace':
      return planUnfitWords({ kind: 'unknown' })
    case 'workspace':
    case 'review':
    case 'local':
      return planUnfitWords({ kind: code.why }, workspace)
    case 'repositories':
      return words.errors.work.repositories(code.name, count, most)
    case 'lead':
    case 'gone':
    case 'busy':
    case 'full':
    case 'unchecked':
    case 'git':
      return workerUnfitWords({ kind: code.why }, name)
    case 'agent':
      return workerUnfitWords({ kind: 'agent', agentId: '' }, name)
    // The words clients already released say of it (`PINNED_SENTENCES`), which a start that fails on a worker says too.
    case 'signed_out':
      return workerUnfitWords({ kind: 'signedOut', agentId: '' }, name)
    case 'agent_starts':
      return workerUnfitWords({ kind: 'agentStarts', agentId: '', ...(code.problem === undefined ? {} : { problem: code.problem }) }, name)
    case 'sandbox':
      return workerUnfitWords({ kind: 'sandbox', problem: code.problem ?? '' }, name)
    case 'disk':
      return code.freeMib === undefined ? undefined : workerUnfitWords({ kind: 'disk', freeMib: code.freeMib }, name)
    case 'model':
      return workerModelWords(name, code.model ?? '')
    case 'fetch':
      return workerUnfitWords(
        {
          kind: 'fetch',
          repository: code.repository ?? words.errors.work.projectRepository,
          problem: code.problem ?? '',
          ...(code.host === undefined ? {} : { host: code.host }),
          ...(code.signIn === undefined ? {} : { signIn: code.signIn }),
        },
        name,
      )
    case 'close_failed':
    case 'unknown':
      return undefined
  }
}
