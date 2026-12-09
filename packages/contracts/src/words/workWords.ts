import type { CodeOf } from '../versions/errorCodes'
import { planUnfitWords, workerModelWords, workerUnfitWords } from '../workers/workerPlacement'
import { fiveOf } from './sentence'

/*
 * What a client says of the codes about a task's work: its changes and presets, the review after a merge, skills and
 * MCP servers, undoing a turn, a branch, screenshots, attaching and reviewing a pull request, running the project,
 * and where a task runs. Each in the words the runtime said before codes; what only the workspace has (its computer's
 * name, and what a worker, a fetch or the merge line said) it says, and a client by its message.
 */

/** Names, the last after "and": Claude Code, Codex and OpenCode. */
const andList = (names: ReadonlyArray<string>) =>
  names.length <= 1 ? (names[0] ?? '') : `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`

/** How many repositories a worker takes, said where a task has more, or none: by who it is. */
const repositoriesWords = (who: string, count: number, most: number) =>
  count === 0
    ? `${who} needs a repository to work in.`
    : most === 1
      ? `${who} takes one repository at a time.`
      : `${who} takes up to ${most} repositories at a time.`

export const presetRefused = ({ why, name = '' }: CodeOf<'PresetRefused'>): string | undefined =>
  why === 'nothing_kept'
    ? 'Say which task, or what parts, to keep.'
    : why === 'name_taken'
      ? `Another preset is called ${name}.`
      : undefined

export const changeRefused = (code: CodeOf<'ChangeRefused'>): string | undefined => {
  const { name = '', repository = '', repositories = [], branch = '' } = code
  switch (code.why) {
    case 'queue_held':
      return 'Ship the waiting commits before merging without the queue.'
    case 'task_gone':
      return 'That task is gone.'
    case 'unnamed':
      return 'A change needs a name: a few words for what it does.'
    case 'no_worktree':
      return 'The task has no worktree of its own here to start a change beside.'
    case 'no_repository':
      return `The task has no repository called ${repository}: ${repositories.join(', ')}.`
    case 'name_taken':
      return `The task has a change called “${name}” already.`
    case 'nothing_below':
      return `The task has no change “${name}” in ${repository} to stack on.`
    case 'nothing_waited':
      return `The task has no change “${name}” in ${repository} to wait for.`
    case 'stacks_and_waits':
      return 'A change either stacks on another or waits for it: not both.'
    case 'branch_taken':
      return `A change of the task is on ${branch} already.`
    case 'worker_repositories':
      return code.count === undefined || code.most === undefined ? undefined : repositoriesWords('A worker', code.count, code.most)
    case 'review_stays':
      return 'A review stays a review.'
    case 'review_from_pull_request':
      return 'Review a PR starts from a pull request.'
    case 'no_reviewer_model':
      return `${name} is reviewed, and no model apart from its lead's can be used to review it right now.`
    case 'merge_line':
    case 'unknown':
      return undefined
  }
}

export const mergeReviewRefused = {
  none_waiting: 'No review after a merge waits on you here.',
  no_lead: 'The task has no lead to fix it.',
  task_gone: 'That task isn’t here any more.',
  no_reviewer: 'Its plan names no reviewer, so there is nobody to review it after it merges.',
  saved_waiting: 'A pull request is waiting to merge with its review already saved. Change this choice after that merge finishes.',
  merged: 'It merged already: what its review after the merge does was settled then.',
  unknown: undefined,
} as const satisfies Record<CodeOf<'MergeReviewRefused'>['why'], string | undefined>

export const skillRefused = ({ why, source = '' }: CodeOf<'SkillRefused'>): string | undefined =>
  why === 'off'
    ? 'Skills are off in this runtime.'
    : why === 'not_github'
      ? `${source} isn't a GitHub repository; paste its address or owner/name.`
      : undefined

export const serverRefused = ({ why, name = '', agents = [] }: CodeOf<'ServerRefused'>): string | undefined => {
  switch (why) {
    case 'not_read':
      return 'This Althar doesn’t read your agents’ settings.'
    case 'not_in_repository':
      return `This project’s repository has no server named ${name}.`
    case 'not_had':
      return `None of your agents has a server named ${name}.`
    case 'no_agent':
      return 'Choose an agent to add it to.'
    case 'bad_name':
      return 'A server’s name is letters, digits, hyphens and underscores.'
    case 'althar':
      return 'althar is the name of Althar’s own server.'
    case 'nowhere':
      return 'Give it an address or a command.'
    case 'both':
      return 'Give it an address or a command, not both.'
    case 'scheme':
      return 'Its address starts with https:// or http://.'
    case 'arguments':
      return 'Only a command takes arguments.'
    case 'variables':
      return 'Only a command takes variables; an address takes headers.'
    case 'headers':
      return 'Only an address takes headers.'
    case 'bad_variable':
      return `${name} isn’t a variable’s name: letters, digits and underscores, not starting with a digit.`
    case 'bad_header':
      return `${name} isn’t a header’s name.`
    case 'taken':
      return `${andList(agents)} already ${agents.length === 1 ? 'has' : 'have'} a server named ${name}.`
    case 'unchanged':
    case 'unknown':
      return undefined
  }
}

/** Why a turn isn't undone, by why: the files it concerns follow. */
const undoRefused = {
  stop_first: 'Stop the agent and its background commands before undoing.',
  not_undoable: 'This message cannot be undone. Open a task’s delivered message with a saved checkpoint.',
  busy: 'Stop the task’s work and helpers before undoing. File restore needs the task’s own worktrees.',
  shared_folder: 'Another task shares this folder. Undo needs a worktree used only by this task.',
  unread: 'The agent has not read this message. Take it back from the queue instead.',
  no_checkpoint: 'This part of the conversation has no saved file checkpoint. Nothing was undone.',
  incomplete_checkpoint: 'This turn has no complete file checkpoint. Nothing was undone.',
  folders_moved: 'The task’s folders moved after this turn. Nothing was undone.',
  edited_between: 'This file was edited between the turns being undone. Keep or move those edits first.',
  changed: 'The task’s changes or folders have changed since this turn. Nothing was undone.',
  outside: 'A file is outside the task’s folder.',
  folder_changed: 'A folder changed since this turn. Nothing was undone.',
  file_changed: 'A file changed since this turn. Nothing was undone.',
  unchecked: 'The task’s files could not be checked. Nothing was undone.',
  branch_changed: 'The task’s branch changed since this turn. Nothing was undone.',
  edited: 'These files changed after the turn. Keep or move those edits before undoing.',
  staged: 'Unstage these files before undoing. Their staged changes have been kept.',
  link: 'This turn changed a link or a submodule. Restore those files with Git instead.',
  unrestored: 'A file could not be restored.',
  interrupted_branch: 'The branch changed while an undo was interrupted. Its saved recovery files have been kept.',
  interrupted_files: 'These files changed during an interrupted undo. Their saved recovery files have been kept.',
  unknown: undefined,
} as const satisfies Record<CodeOf<'UndoRefused'>['why'], string | undefined>

export const undoRefusedWords = ({ why, files }: CodeOf<'UndoRefused'>): string | undefined => {
  const said = undoRefused[why]
  return said === undefined ? undefined : `${said} ${files.join(', ')}`.trim()
}

export const branchRefused = ({
  why,
  repository = '',
  branch = '',
  where = '',
  said = '',
}: CodeOf<'BranchRefused'>): string | undefined => {
  switch (why) {
    case 'no_clone':
      return `${repository} has no clone on this computer to make a branch from.`
    case 'bad_name':
      return `A branch can’t be called “${branch}”: no spaces, and no / or . at its end.`
    case 'not_connected':
      return `${repository}’s remote isn’t on a code host Althar is connected to. Connect it in Settings, or make the branch with git.`
    case 'unreachable':
      return `Althar couldn’t reach ${where}. Try again.`
    case 'branches_unread':
      return `Althar couldn’t reach ${where} to read its branches. Try again.`
    case 'unread':
      return `Althar couldn’t read ${branch} on ${where}. Try again.`
    case 'not_taken':
      return `${where} didn’t take the new branch: ${said}`
    case 'unknown':
      return undefined
  }
}

export const screenshotsRefused = ({ why, caption = '', service = '', noun = '' }: CodeOf<'ScreenshotsRefused'>): string | undefined => {
  switch (why) {
    case 'unkept':
      return `Althar no longer keeps the picture for “${caption}”. Ask the lead to take it again, or leave it out.`
    case 'all_left_out':
      return 'Every screenshot is left out. Choose at least one to post.'
    case 'none':
      return 'There are no screenshots to post yet.'
    case 'no_pictures':
      return `${service} doesn’t take pictures in a ${noun}’s conversation, so Althar can’t post screenshots there.`
    case 'unknown':
      return undefined
  }
}

export const attachRefused = (code: CodeOf<'AttachRefused'>): string | undefined => {
  const { name = '', state = '', branch = '', path = '', pushes = '', task = '', files = [], repositories = [], said = '' } = code
  switch (code.why) {
    case 'task_closed':
      return `The task is ${state}: only an open one follows a pull request.`
    case 'link_unconnected':
      return 'Althar isn’t connected to where that link points. Connect its host in Settings, then attach it.'
    case 'not_a_pull_request':
      return 'That link isn’t to a pull request.'
    case 'other_repository':
      return `That pull request is on ${path}, which isn’t one of the task’s repositories.`
    case 'no_number':
      return 'Give the pull request’s link, or its number: #123.'
    case 'repository_unconnected':
      return 'The task’s repository isn’t on a code host Althar is connected to. Connect it in Settings.'
    case 'several':
      return `The task changes several repositories (${repositories.join(', ')}): give the pull request’s link.`
    case 'not_there':
      return 'That pull request isn’t there, or Althar’s sign-in can’t see it.'
    case 'host_said':
      return `The host said: ${said}`
    case 'closed':
      return `${name} is ${state}: only an open one can be attached.`
    case 'unplaced':
      return `The host doesn’t say where ${name}’s branch is, so Althar can’t tell it’s one this task pushes to.`
    case 'fork_gone':
      return `${name}’s branch was on a fork that is gone.`
    case 'edits_disabled':
      return `${name} is from ${path} and maintainer edits are disabled. Ask the author to allow maintainer edits, then attach it.`
    case 'cant_push':
      return `Your account can’t push to ${path}. Sign in with an account that can edit ${name}’s branch.`
    case 'elsewhere':
      return `${name}’s branch, ${branch}, is on ${path}, which this task doesn’t push to: it pushes to ${pushes}.`
    case 'followed':
      return `Task ${task} follows ${name} already. Abandon it first, or leave ${name} to it.`
    case 'sent_to':
      return `Task ${task}’s work goes to ${name}. Abandon it first, or leave ${name} to it.`
    case 'unfetched':
      return `Althar couldn’t fetch ${name}’s branch, ${branch}, from ${path}.`
    case 'branch_taken':
      return `A branch called ${branch} is in its repository already, from before. Delete or rename it, then attach ${name}.`
    case 'lead_working':
      return `Its lead is at work in its worktree. Stop it, or wait for its turn to end, then attach ${name}.`
    case 'uncommitted':
      return `What isn’t committed in its worktree would be lost: ${fiveOf(files)}. Commit it or drop it, then attach ${name}.`
    case 'conflicts':
      return `The task’s own commits conflict with ${name}’s head in ${fiveOf(files)}, so its branch stays as it was.`
    case 'unknown':
      return undefined
  }
}

export const reviewRefused = (code: CodeOf<'ReviewRefused'>): string | undefined => {
  const { name = '', state = '', path = '', repositories = [], said = '' } = code
  switch (code.why) {
    case 'link_unconnected':
      return 'Althar isn’t connected to where that link points, so it can’t read the pull request. The person connects its host in Settings.'
    case 'not_a_pull_request':
      return 'That link isn’t a pull request.'
    case 'other_repository':
      return `That pull request is on ${path}, which isn’t one of the project’s repositories.`
    case 'no_number':
      return 'Give the pull request’s link, or its number: #123.'
    case 'repository_unconnected':
      return 'The project’s repository isn’t on a host Althar is connected to. The person connects it in Settings.'
    case 'several':
      return `Several of the project’s repositories are on a connected host (${repositories.join(', ')}): give the pull request’s link.`
    case 'not_there':
      return 'That pull request isn’t there, or Althar’s sign-in can’t see it.'
    case 'host_said':
      return `The host said: ${said}`
    case 'unsupported':
      return 'This host does not support reviews through its adapter.'
    case 'closed':
      return `That ${name} is ${state}, so there’s nothing to review.`
    case 'unfetched':
      return `Althar couldn’t fetch the ${name}’s code (${said}). Try again, or tell the person.`
    case 'head_moved':
      return `The ${name}'s head moved while fetching it. Read the current change and start its review again.`
    case 'no_agent':
      return 'Althar has no such agent.'
    case 'settled':
      return 'That task is settled: start a review of its own instead.'
    case 'nothing_to_run':
      return 'This task reviews no pull request, so there’s nothing to run.'
    case 'copy_elsewhere':
      return 'The pull request’s copy isn’t on this computer, so it can’t run here.'
    case 'nothing_runs':
      return 'This task reviews no pull request, so nothing of it runs.'
    case 'unknown':
      return undefined
  }
}

/** Why it can't run as asked; what names the workspace's computer, and what a worker or a fetch said, the workspace says. */
export const launchRefused = (code: CodeOf<'LaunchRefused'>): string | undefined => {
  const { repository = '', repositories = [], runnable = '', worker = '', on, port } = code
  switch (code.why) {
    case 'no_repository_named':
      return `There's no repository called ${repository} ${code.task === true ? 'in the task' : 'in the project'}. Its repositories: ${repositories.join(', ') || 'none'}.`
    case 'branch_in_worktree':
      return 'A branch runs in a copy of its own, not in a task’s worktree.'
    case 'aside':
      return 'An aside doesn’t run the project: nothing is installed in its copy, so it answers fast. Make it a task to run it.'
    case 'task_not_here':
      return 'The task has no worktree here to run.'
    case 'runnable_gone':
      return 'The project has nothing like that to run any more.'
    case 'task_repository_not_here':
      return 'The task has no worktree of its repository here to run it in.'
    case 'no_way_to_run':
      return `Althar can't tell how ${repositories.join(' or ')} runs${on === undefined ? '' : ` on ${on}`}: it has no dev, start or serve script, Procfile or Makefile target. Ask the coordinator to keep how it runs.`
    case 'worker_old':
      return `This workspace can’t run commands on ${worker}: update Althar here.`
    case 'worker_taken':
      return `${worker} took another task just now, and its release works on one task at a time. Update it to run tasks side by side, or run this once that’s done.`
    case 'project_removed':
      return 'This project has been removed.'
    case 'other_repository':
      return `${runnable} runs in another repository than ${repository}, so it can't run on its branch or pull request.`
    case 'which_repository':
      return `Say which repository it runs, as repository: ${repositories.join(', ')}.`
    case 'which_repository_in':
      return `Say which repository it runs in, as repository: ${repositories.join(', ')}.`
    case 'preview_stopped':
      return 'This preview isn’t running now.'
    case 'preview_unreached':
      return port === undefined
        ? undefined
        : `The worker couldn’t reach the app on port ${port}. Check that the run listens there, on localhost or every address.`
    case 'worker_no_task':
      return `It runs on ${worker} for no task, where no terminal opens from here. Its output is in its run.`
    case 'no_worktree_for_worker':
      return 'The task has no worktree on this computer to open on its worker.'
    case 'worker_no_terminals':
      return `This workspace can’t open terminals on ${worker}: update Althar here.`
    case 'project_off_computer':
      return 'The project has no repository on this computer.'
    case 'task_off_computer':
      return 'The task has no worktree on this computer.'
    case 'project_not_here':
    case 'repository_not_here':
    case 'none_to_keep':
    case 'none_to_run_in':
    case 'worker_refused':
    case 'worker_said':
    case 'unfetched':
    case 'unknown':
      return undefined
  }
}

/** Where a task runs that can't be as asked, by why: as a worker's check or the task's plan says it, by the worker's name. */
export const placementRefused = (code: CodeOf<'PlacementRefused'>): string | undefined => {
  const { name = 'That worker', count = 0, most = 1, workspace } = code
  switch (code.why) {
    case 'aside':
      return 'An aside runs on the workspace.'
    case 'none_free':
      return 'No worker is free for this task now.'
    case 'started':
      return 'This task has started already, so where it runs can’t change now.'
    case 'not_under_way':
      return 'Only a task under way moves. One not started yet runs where its plan places it, and one that ended stays where it ran.'
    case 'not_brought_back':
      return `${name} couldn’t bring its work back just now, so it stays there. Reconnect it and move it again, or move it from what its last turn brought back.`
    // Connected, its work there is the task's newest: never left behind, so the task stays with it until it comes back.
    case 'kept_there':
      return code.problem === undefined
        ? `${name} has work that hasn’t come back yet, so the task stays there with it. Try the move again in a moment.`
        : `${name} has work that hasn’t come back yet, so the task stays there with it: ${code.problem}`
    case 'on_worker':
      return `This task runs on ${name}. Move it to ${workspace ?? 'the workspace'} first, then to Local.`
    case 'update_workspace':
      return planUnfitWords({ kind: 'unknown' })
    case 'workspace':
    case 'review':
    case 'local':
      return planUnfitWords({ kind: code.why }, workspace)
    case 'repositories':
      return repositoriesWords(code.name ?? 'A worker', count, most)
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
          repository: code.repository ?? 'the project’s repository',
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
