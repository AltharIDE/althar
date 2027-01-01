/* What a client says of an error’s code (contracts’ words/errorWords.ts). */

import { formats } from '../../formats'

const { list, number } = formats('en-GB')

/** A couple of files by name, the rest counted: a.ts, b.ts and 3 more. */
const fewOf = (files: ReadonlyArray<string>) => {
  const names = files.map((file) => file.slice(file.lastIndexOf('/') + 1))
  return list(names.length <= 2 ? names : [...names.slice(0, 2), `${names.length - 2} more`])
}

/** A size as the interface says it: 2.3 GB, 14 GB, 640 MB, under 1 MB. */
const size = (bytes: number) => {
  const gb = bytes / 1024 ** 3
  if (bytes < 1024 ** 2) return bytes <= 0 ? 'no space' : 'under 1 MB'
  if (gb < 1) return `${Math.round(bytes / 1024 ** 2)} MB`
  return `${gb < 10 ? gb.toFixed(1) : Math.round(gb)} GB`
}

/** A branch a task can't merge into: its default branch where it isn't named, and the files in the way. */
interface Merge {
  readonly into?: string | undefined
  readonly files: ReadonlyArray<string>
  readonly detail: string
  readonly change?: string | undefined
}

const DEFAULT_BRANCH = 'the default branch'

export const general = {
  /** Said of an error with no words for it, where its home sent none either. */
  unsaid: 'Althar couldn’t do that.',

  /** A workspace of another major version than this client: which of the two to update. */
  version: {
    /** The workspace says this client’s own version and refuses it all the same. */
    split: 'This workspace’s host and its runtime are different releases of Althar. Update Althar on the workspace, then connect again.',
    newerWorkspace: 'This workspace runs a newer Althar than this one. Update this one, then connect again.',
    olderWorkspace: 'This workspace runs an older Althar than this one. Update Althar on the workspace, then connect again.',
  },

  /** Files by their paths, five at most, the rest counted: a.ts, b.ts, c.ts, d.ts, e.ts and 2 more. */
  fiveOf: (files: ReadonlyArray<string>) =>
    files.length <= 5 ? files.join(', ') : `${files.slice(0, 5).join(', ')} and ${files.length - 5} more`,

  /** Sentences of codes that need no table of their own, by the code. */
  codes: {
    noClientVersion: (runtimeVersion: number) =>
      `This client didn’t say which API version it speaks; this runtime serves version ${runtimeVersion}.`,
    workspaceLacks: 'This workspace runs an older Althar, without this yet. Update Althar on the workspace to use it.',
    workspaceKeeps: 'This workspace doesn’t take that from a window on another computer yet.',
    personRequired: {
      socket: 'This workspace doesn’t take that from this connection yet.',
      trackers: 'Connect or remove a tracker in the person’s own window.',
      unknown: undefined,
    },
    forbidden: {
      admin: 'Pair and remove devices from a window over SSH, or on the workspace itself.',
      goals: 'Set goals from Althar’s window on the workspace itself.',
      network: 'This workspace’s HTTPS access is set on its host: run althar-host configure-network there.',
      unknown: undefined,
    },
    /** Something looked at changed before the press: the branch, the task’s folder, or (unsaid which) the pull request. */
    changedSinceSeen: {
      branch: 'The branch changed since you looked. Look again, then push.',
      folder: 'The task’s folder changed since you looked. Look again, then remove it.',
      pullRequest: 'The pull request changed since you looked. Look again, then accept it.',
      unknown: undefined,
    },
    draftChanged: {
      review: 'The review draft changed since you looked. Look again, then post it.',
      issue: 'The issue draft changed since you looked. Look again, then file it.',
      automation: 'The automation changed since you looked. Look at it again first.',
      unknown: undefined,
    },
    /** `free` and `needed` are sizes in bytes. */
    noRoom: (free: number, needed: number) =>
      `The disk where task folders go has ${size(free)} free, and this task’s folder needs about ${size(needed)}. Free some space there, then try again.`,
    sessionRunning: 'An agent is already working on this task.',
    noSession: 'The task isn’t running.',
    retryRefused: 'There is no failed turn or lost connection to try again.',
    nothingToClear: 'The view is already clear.',
    alreadyDelivered: 'The agent already has that message.',
    attentionClosed: 'That call is closed.',
    questionUnanswered: 'Answer each question: pick an option, or write your own.',
    alwaysNotOffered: "That can't be kept as a rule. Answer it once.",
    nothingToWaitFor: "The agent didn't say when its limit resets. Pick another model, or try again.",
    notHeld: "The step isn't waiting for its usage limit any more.",
    rulesChanged: "The project's rules changed meanwhile. Make the change again.",
    notARepository: (path: string) => `${path} isn't a git repository. Choose another folder.`,
    branchNotFound: (repository: string, branch: string) => `${repository} has no branch ${branch}, on its remote or here.`,
    unknownAgent: (agentId: string) => `Althar has no agent called ${agentId}.`,
    notConnected: (service: string | undefined) => `Althar isn't connected to ${service ?? 'that service'}. Connect it, then try again.`,
    notAnIssue: (what: string) => `That link is to a ${what}, not an issue.`,
    cliUnanswered: (tool: string) => `${tool} didn't answer in time. Try again in a moment.`,
    cliElsewhere: (tool: string, address: string) =>
      `Althar only gives ${tool}'s sign-in to a server it knows, over HTTPS. ${address} isn't one.`,
    otherAccount: (login: string, expected: string) =>
      `This token is ${login}'s. Make one as ${expected}, or connect ${login} as well from the list.`,
    /** `line` is the command that signs the account out. */
    signOutFailed: (line: string) => `Couldn't sign this account out. Try again, or run ${line} in Terminal.`,
    outwardUncertain: 'That may have gone through. Check on the host before trying again.',
    /** A draft or changes that can’t change now, where the workspace doesn’t say where they stand. */
    draftClosed: 'That issue draft can’t change now.',
    changesClosed: 'Those issue changes can’t change now.',
    reviewDraftClosed: 'That review draft can’t change now.',
    draftUntitled: 'An issue needs a title.',
    /** A command a rule would allow is on the project’s Never or Always ask me list. */
    ruleOnAnotherList: (pattern: string, list: 'never' | 'ask', exact: boolean) => {
      const name = list === 'never' ? '“Never”' : '“Always ask me”'
      return exact
        ? `“${pattern}” is on ${name}. Take it off ${name} first.`
        : `Commands starting “${pattern}” are on ${name}. Take them off ${name} first.`
    },
    commandIdReused: 'Something went wrong. Try again.',
    optionUnavailable: (value: string) => `The agent doesn't offer ${value}.`,
    turnInProgress: 'The lead is still on its last turn.',
    coordinatorUnavailable: (name: string) => `${name} isn't signed in. Sign it in, or pick another agent for the coordinator.`,
    databaseInUse: 'Another copy of Althar is using this profile.',
    /** The disk its record is on has no room left: nothing of what was asked is kept. */
    diskFull: 'The disk Althar keeps its data on is full, so it couldn’t save that. Free some space, then try again.',
    requestFailed: 'Althar could not complete this action.',
    connectionClosed: 'The Althar connection closed.',
    /** `tool` is Claude Code or Codex. */
    openElsewhere: (tool: string) => `${tool} still has this conversation open in another window. Close it there and send again.`,
    instructionsTooLong: (most: number) => `Instructions are at most ${number(most)} characters.`,
  },

  /** What isn't there any more, by the noun the interface says; `thing` where the workspace doesn't say what. */
  gone: {
    project: "That project isn't there any more.",
    task: "That task isn't there any more.",
    worktree: "That task’s worktree isn't there any more.",
    message: "That message isn't there any more.",
    plan: "That plan isn't there any more.",
    automation: "That automation isn't there any more.",
    call: "That call isn't there any more.",
    agent: "That agent isn't there any more.",
    folder: "That folder isn't there any more.",
    account: "That account isn't there any more.",
    repository: "That repository isn't there any more.",
    output: "That output isn't there any more.",
    document: "That document isn't there any more.",
    file: "That file isn't there any more.",
    note: "That note isn't there any more.",
    preset: "That preset isn't there any more.",
    helper: "That helper isn't there any more.",
    change: "That change isn't there any more.",
    thing: "That thing isn't there any more.",
  },

  /** What isn't there any more that is said its own way: what a workspace's workers and windows elsewhere ask of it, by its name where it has one. */
  goneOwnWay: {
    remote: () => 'Its repositories have no remote to push to. Add one with git, then push again.',
    offered_model: () =>
      'No account this project uses offers that model. Allow the account that does in the project’s settings, or pick another model.',
    worker: () => 'This workspace has no such worker.',
    project_here: () => 'That project isn’t in this workspace.',
    worker_file: () => 'This worker file is unavailable.',
    task_file: (name: string) => `The task has no file at ${name}.`,
    terminal: (name: string) => `No terminal ${name}.`,
    picture: () => 'This picture isn’t kept here.',
    snapshot: () => 'This folder snapshot is unavailable.',
    preview: () => 'This worker preview connection is unavailable.',
  },

  /** Why a task can't be abandoned, reopened, renamed or have its folder removed, by why. */
  taskRefused: {
    merged: 'The task is merged.',
    branch_gone: 'The task’s worktree and branch are gone.',
    abandoned: 'The task is abandoned. Reopen it to carry on.',
    no_title: 'Give the task a title.',
    title_too_long: 'Keep the title to a few words.',
    folder_in_use: 'Something is running in the task’s folder. Stop it, then remove the folder.',
    folder_in_way: 'Something else is where the task’s folder goes. Move it away, then try again.',
    no_lead: 'The task has no lead to change.',
    pull_open: 'Its pull request is open, so it waits there: merge or close it first.',
    no_board: 'A chat with no project has no board to go on.',
    unknown: undefined,
  },

  /** Why a task can't ship as asked, by why. */
  shipRefused: {
    held: 'These commits wait for Ship, which runs the review first.',
    working: 'The task is at work. Ship once it’s done.',
    nothing: 'Nothing waits to ship.',
    not_shipping: 'The task isn’t shipping now, so there is no route to change.',
    merging: 'It’s merging already: the merge reached its host before the change.',
    unknown: undefined,
  },

  /**
   * Why a task won't merge here, by why: in a few words, a couple of files by name. Where its default branch isn't on
   * the workspace, the workspace says so itself, naming its computer as only it can (`missing`).
   */
  cantMerge: {
    pull_request: () => 'The task has a pull request: merge it there.',
    settled: () => 'The task is settled.',
    changed: () => 'The task’s branch changed since you looked. Look again, then merge.',
    conflicts: ({ into = DEFAULT_BRANCH, files, detail }: Merge) =>
      `It conflicts with ${into} in ${files.length > 0 ? fewOf(files) : detail}.`,
    resolving: ({ into = DEFAULT_BRANCH, files, detail }: Merge) =>
      `It conflicts with ${into} in ${files.length > 0 ? fewOf(files) : detail}. The lead is resolving it.`,
    busy: ({ into = DEFAULT_BRANCH, files }: Merge) =>
      files.length > 0
        ? `Your ${into} checkout has uncommitted changes to ${fewOf(files)}.`
        : `Your ${into} checkout has changes in the way.`,
    submodule: ({ files, detail }: Merge) =>
      `Submodule ${files[0] ?? detail} has uncommitted changes, or isn’t at the commit recorded for it.`,
    unreadable: () => 'Couldn’t read the default branch’s checkout. Nothing was merged.',
    untracked: ({ into = DEFAULT_BRANCH, files }: Merge) =>
      `Your ${into} checkout has ${files.length === 1 ? 'an untracked file' : 'untracked files'} in the way: ${fewOf(files)}.`,
    moved: ({ detail }: Merge) => `${detail} moved meanwhile. Merge again.`,
    missing: () => undefined,
    nothing: ({ into = DEFAULT_BRANCH }: Merge) => `Its work is already in ${into}: there's nothing to merge.`,
    astray: ({ into = DEFAULT_BRANCH, detail, change = 'It' }: Merge) =>
      `${change} goes into ${detail}, not ${into}. Point it at ${into} on its host, then merge again.`,
    unknown: () => undefined,
  },

  /** Why a task's work on its worker didn't reach its code host, by why, with the worker by its name; `said` is what git said there, led by a space, or nothing. */
  notInWorkspace: {
    // A workspace of the release before, which copied a task's work back.
    unsent: (name: string) => `${name} hasn’t sent the task’s last work back yet. Try again in a moment.`,
    kept: (name: string) => `${name} isn’t connected, so the lead’s work there can’t be reached. Try again once it’s back.`,
    old: (name: string) => `${name} runs an older release, so the lead’s work there can’t be reached. Update it in Settings › Computers.`,
    sign_in: (name: string, said: string) =>
      `${name} isn’t signed in to the code host for git, so it can’t push the task’s branch.${said} Sign in there (gh auth login, then gh auth setup-git), then try again.`,
    push: (name: string, said: string) => `Couldn’t get the lead’s work from ${name}.${said}`,
  },

  /** Why a task has no pull request to open, by why, with the files it concerns where it names them (else empty). */
  noChangeToOpen: {
    working: () => "The task's work isn't done yet.",
    settled: () => 'The task is settled.',
    opened: () => 'The task already has its pull request.',
    nothing: () => 'Every commit is in a pull request already.',
    uncommitted: (files: string) =>
      `The lead left changes it didn’t commit${files === '' ? '' : `, in ${files}`}. Ask it to commit them, then open the pull request again.`,
    conflicts: (files: string) =>
      `It conflicts with the default branch${files === '' ? '' : `, in ${files}`}. Ask the lead to merge the default branch in, then open the pull request again.`,
    /** Its folder is on another branch, or on none (empty): what is there isn't the change's own. */
    elsewhere: (branch: string, on: string) =>
      `The folder of ${branch} is on ${on === '' ? 'no branch' : on}, so nothing was pushed. Put it back on ${branch}, then try again.`,
  },
}
