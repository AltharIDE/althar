/*
 * What is said of work (contracts’ words/workWords.ts): what is refused of reviews, launches, changes and workers. And
 * the other words the contract says of work: a worker and why it can't take a task (workers/workerPlacement.ts), what
 * waits on the person (attention/waiting.ts), when an automation runs (automations/schedules.ts), a screenshot's note, a
 * model's default and the kinds of request a rule keeps.
 */

import { formats } from '../../formats'

const { list, plural } = formats('en-GB')

/** How many repositories a worker takes, said where a task has more, or none: by who it is, a worker where unnamed. */
const repositories = (who: string | undefined, count: number, most: number) => {
  const name = who ?? 'A worker'
  return count === 0
    ? `${name} needs a repository to work in.`
    : most === 1
      ? `${name} takes one repository at a time.`
      : `${name} takes up to ${most} repositories at a time.`
}

/** A change of a task, as a refusal to start or ship it names it. */
interface Change {
  readonly name: string
  readonly repository: string
  readonly repositories: ReadonlyArray<string>
  readonly branch: string
}

/** A server of an agent’s, and the agents that have one of its name. */
interface Server {
  readonly name: string
  readonly agents: ReadonlyArray<string>
}

/** A branch not made or read. `where` is its code host or remote, `said` what that said. */
interface Branch {
  readonly repository: string
  readonly branch: string
  readonly where: string
  readonly said: string
}

/** A pull request not attached to a task. */
interface Attach {
  /** The pull request, as its host names it: #123. */
  readonly name: string
  readonly state: string
  readonly branch: string
  /** The repository on its host. */
  readonly path: string
  /** Where the task pushes. */
  readonly pushes: string
  /** Another task, by its number or title. */
  readonly task: string
  /** The files in the way, five at most, as `general.fiveOf` says them. */
  readonly files: string
  readonly repositories: ReadonlyArray<string>
  /** What the host said. */
  readonly said: string
}

/** A pull request not reviewed; `name` is what its host calls one (pull request). */
interface Review {
  readonly name: string
  readonly state: string
  readonly path: string
  readonly repositories: ReadonlyArray<string>
  readonly said: string
}

/** A project that can't be run as asked. */
interface Launch {
  readonly repository: string
  readonly repositories: ReadonlyArray<string>
  /** Whether the repositories are the task’s, rather than the project’s. */
  readonly inTask: boolean
  /** What was asked to run. */
  readonly runnable: string
  readonly worker: string
  /** The system it would run on, where known. */
  readonly on?: string | undefined
}

export const work = {
  /** A worker the person picked that has no name to say. */
  thatWorker: 'That worker',
  /** The workspace, where it has no name to say. */
  theWorkspace: 'the workspace',
  /** A repository a worker can't fetch, where it has no name to say. */
  projectRepository: 'the project’s repository',

  /** A worker as the window names it where the person gave it no name: by its system and the end of its id. */
  workerName: {
    mac: (id: string) => `Mac worker ${id}`,
    windows: (id: string) => `Windows worker ${id}`,
    linux: (id: string) => `Linux worker ${id}`,
  },

  /** How many repositories a worker takes, where a task has more, or none. */
  repositories,

  /** Why a worker can't fetch a repository from its code host: what git said there, and how to sign it in. */
  cantFetch: (
    name: string,
    {
      repository,
      host,
      said,
      signIn,
    }: {
      readonly repository: string
      readonly host?: string | undefined
      readonly said: string
      readonly signIn?: ReadonlyArray<string> | undefined
    },
  ) => {
    const where = host === undefined ? repository : `${repository} from ${host}`
    const fix =
      signIn === undefined || signIn.length === 0
        ? 'Sign its git in to the code host there, with a credential helper or an SSH key the host accepts.'
        : `Sign its git in there: run ${signIn.join(', then ')}.`
    return `${name} can’t fetch ${where}${said === '' ? '.' : `: ${said}.`} ${fix}`
  },

  /** What a worker lacks for a task, in a line: what it installs first, and what its lead has to set up, each with why. */
  needs: {
    installs: (tools: ReadonlyArray<string>) => `Installs ${tools.join(', ')} first`,
    lead: (tools: ReadonlyArray<{ readonly tool: string; readonly why: string }>) =>
      `Needs ${tools.map(({ tool, why }) => `${tool} (${why})`).join(', ')}: its lead sets it up`,
    both: (parts: ReadonlyArray<string>) => parts.join('; '),
  },

  /** Why no worker can take a task, whichever worker. */
  planUnfit: {
    unknown: 'Update the workspace to run this task on a worker.',
    workspace: (workspace: string) => `This task runs on ${workspace}.`,
    review: (workspace: string) => `Reviews of pull requests run on ${workspace}.`,
    local: 'Choose Worktree to run it on a worker.',
    lead: 'Choose a lead to run it on a worker.',
  },

  /** Why one worker can't take a task, by its name. */
  workerUnfit: {
    gone: (name: string) => `${name} isn’t connected to this project now.`,
    busy: (name: string) => `${name} has no room for another task now.`,
    full: (name: string) => `${name} is out of disk space or memory.`,
    lead: 'Choose a lead to run it on a worker.',
    // Pinned: the words clients released before codes say it in (`PINNED_SENTENCES`).
    agent: (name: string) => `${name} doesn’t have the lead’s agent.`,
    // As a refusal's code says it (`placementRefused`): where it's put right, and the agent's own words where it said why.
    signedOut: (name: string) => `The lead’s agent isn’t signed in on ${name}. Sign it in from its sheet in Settings › Computers.`,
    unchecked: (name: string) =>
      `${name} hasn’t checked it can run a task yet. A worker checks itself as it starts, and an older one updates itself within the hour.`,
    /** `problem` is the agent’s own words. */
    agentStarts: (name: string, problem: string | undefined) =>
      problem === undefined
        ? `${name} hasn’t started the lead’s agent once yet: it does as the agent signs in there.`
        : `The lead’s agent couldn’t start on ${name}: ${problem}`,
    sandbox: (name: string, problem: string) =>
      problem === 'NoUserNamespaces'
        ? `${name} can’t start its agents’ sandbox until its administrator allows it once: Settings › Computers has the command.`
        : `${name} can’t start its agents’ sandbox. Settings › Computers says what it found.`,
    disk: (name: string, freeGb: number) => `${name} has only ${freeGb.toFixed(1)} GB free, too little for a task.`,
    git: (name: string) => `${name} has no git, which a task’s checkout needs.`,
  },

  /** Where a worker's agent doesn't offer the lead's model there, by the worker's name and the model's. */
  workerModel: (name: string, model: string) => `${name} doesn’t offer ${model}. Pick a model it has.`,

  /** The line under Run on, where the person asked for any free worker and none is. */
  noWorkerFree: 'No worker is free for this task now.',

  /** Where a task runs that can't be as asked, by why, beyond what a worker's check says. */
  placementRefused: {
    aside: 'An aside runs on the workspace.',
    none_free: 'No worker is free for this task now.',
    started: 'This task has started already, so where it runs can’t change now.',
    not_under_way: 'Only a task under way moves. One not started yet runs where its plan places it, and one that ended stays where it ran.',
    not_brought_back: (name: string) =>
      `${name} couldn’t bring its work back just now, so it stays there. Reconnect it and move it again, or move it from what its last turn brought back.`,
    // Connected, its work there is the task's newest: never left behind, so the task stays with it until it comes back.
    kept_there: (name: string, problem: string | undefined) =>
      problem === undefined
        ? `${name} has work that hasn’t come back yet, so the task stays there with it. Try the move again in a moment.`
        : `${name} has work that hasn’t come back yet, so the task stays there with it: ${problem}`,
    on_worker: (name: string, home: string) => `This task runs on ${name}. Move it to ${home} first, then to Local.`,
  },

  presetRefused: {
    nothing_kept: 'Say which task, or what parts, to keep.',
    name_taken: (name: string) => `Another preset is called ${name}.`,
  },

  changeRefused: {
    queue_held: () => 'Ship the waiting commits before merging without the queue.',
    task_gone: () => 'That task is gone.',
    unnamed: () => 'A change needs a name: a few words for what it does.',
    no_worktree: () => 'The task has no worktree of its own here to start a change beside.',
    no_repository: ({ repository, repositories: has }: Change) => `The task has no repository called ${repository}: ${has.join(', ')}.`,
    name_taken: ({ name }: Change) => `The task has a change called “${name}” already.`,
    nothing_below: ({ name, repository }: Change) => `The task has no change “${name}” in ${repository} to stack on.`,
    nothing_waited: ({ name, repository }: Change) => `The task has no change “${name}” in ${repository} to wait for.`,
    stacks_and_waits: () => 'A change either stacks on another or waits for it: not both.',
    branch_taken: ({ branch }: Change) => `A change of the task is on ${branch} already.`,
    review_stays: () => 'A review stays a review.',
    review_from_pull_request: () => 'Review a PR starts from a pull request.',
    no_reviewer_model: ({ name }: Change) => `${name} is reviewed, and no model apart from its lead's can be used to review it right now.`,
    merge_line: () => undefined,
    unknown: () => undefined,
  },

  mergeReviewRefused: {
    none_waiting: 'No review after a merge waits on you here.',
    no_lead: 'The task has no lead to fix it.',
    task_gone: 'That task isn’t here any more.',
    no_reviewer: 'Its plan names no reviewer, so there is nobody to review it after it merges.',
    saved_waiting: 'A pull request is waiting to merge with its review already saved. Change this choice after that merge finishes.',
    merged: 'It merged already: what its review after the merge does was settled then.',
    unknown: undefined,
  },

  skillRefused: {
    off: 'Skills are off in this runtime.',
    not_github: (source: string) => `${source} isn't a GitHub repository; paste its address or owner/name.`,
  },

  serverRefused: {
    not_read: () => 'This Althar doesn’t read your agents’ settings.',
    not_in_repository: ({ name }: Server) => `This project’s repository has no server named ${name}.`,
    not_had: ({ name }: Server) => `None of your agents has a server named ${name}.`,
    no_agent: () => 'Choose an agent to add it to.',
    bad_name: () => 'A server’s name is letters, digits, hyphens and underscores.',
    althar: () => 'althar is the name of Althar’s own server.',
    nowhere: () => 'Give it an address or a command.',
    both: () => 'Give it an address or a command, not both.',
    scheme: () => 'Its address starts with https:// or http://.',
    arguments: () => 'Only a command takes arguments.',
    variables: () => 'Only a command takes variables; an address takes headers.',
    headers: () => 'Only an address takes headers.',
    bad_variable: ({ name }: Server) => `${name} isn’t a variable’s name: letters, digits and underscores, not starting with a digit.`,
    bad_header: ({ name }: Server) => `${name} isn’t a header’s name.`,
    taken: ({ name, agents }: Server) =>
      plural(agents.length, {
        one: `${list(agents)} already has a server named ${name}.`,
        other: `${list(agents)} already have a server named ${name}.`,
      }),
    unchanged: () => undefined,
    unknown: () => undefined,
  },

  /** Why a turn isn't undone, by why: the files it concerns follow (`undoFiles`). */
  undoRefused: {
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
  },

  /** Why a turn isn't undone (`said`, one of `undoRefused`), with the files it concerns after it. */
  undoFiles: (said: string, files: ReadonlyArray<string>) => `${said} ${files.join(', ')}`.trim(),

  branchRefused: {
    no_clone: ({ repository }: Branch) => `${repository} has no clone on this computer to make a branch from.`,
    bad_name: ({ branch }: Branch) => `A branch can’t be called “${branch}”: no spaces, and no / or . at its end.`,
    not_connected: ({ repository }: Branch) =>
      `${repository}’s remote isn’t on a code host Althar is connected to. Connect it in Settings, or make the branch with git.`,
    unreachable: ({ where }: Branch) => `Althar couldn’t reach ${where}. Try again.`,
    branches_unread: ({ where }: Branch) => `Althar couldn’t reach ${where} to read its branches. Try again.`,
    unread: ({ branch, where }: Branch) => `Althar couldn’t read ${branch} on ${where}. Try again.`,
    not_taken: ({ where, said }: Branch) => `${where} didn’t take the new branch: ${said}`,
    unknown: () => undefined,
  },

  /** `caption` names a picture, `service` a code host, and `noun` what it calls a pull request. */
  screenshotsRefused: {
    unkept: (caption: string) => `Althar no longer keeps the picture for “${caption}”. Ask the lead to take it again, or leave it out.`,
    all_left_out: 'Every screenshot is left out. Choose at least one to post.',
    none: 'There are no screenshots to post yet.',
    no_pictures: (service: string, noun: string) =>
      `${service} doesn’t take pictures in a ${noun}’s conversation, so Althar can’t post screenshots there.`,
    unknown: undefined,
  },

  attachRefused: {
    task_closed: ({ state }: Attach) => `The task is ${state}: only an open one follows a pull request.`,
    link_unconnected: () => 'Althar isn’t connected to where that link points. Connect its host in Settings, then attach it.',
    not_a_pull_request: () => 'That link isn’t to a pull request.',
    other_repository: ({ path }: Attach) => `That pull request is on ${path}, which isn’t one of the task’s repositories.`,
    no_number: () => 'Give the pull request’s link, or its number: #123.',
    repository_unconnected: () => 'The task’s repository isn’t on a code host Althar is connected to. Connect it in Settings.',
    several: ({ repositories: has }: Attach) => `The task changes several repositories (${has.join(', ')}): give the pull request’s link.`,
    not_there: () => 'That pull request isn’t there, or Althar’s sign-in can’t see it.',
    host_said: ({ said }: Attach) => `The host said: ${said}`,
    closed: ({ name, state }: Attach) => `${name} is ${state}: only an open one can be attached.`,
    unplaced: ({ name }: Attach) => `The host doesn’t say where ${name}’s branch is, so Althar can’t tell it’s one this task pushes to.`,
    fork_gone: ({ name }: Attach) => `${name}’s branch was on a fork that is gone.`,
    edits_disabled: ({ name, path }: Attach) =>
      `${name} is from ${path} and maintainer edits are disabled. Ask the author to allow maintainer edits, then attach it.`,
    cant_push: ({ name, path }: Attach) => `Your account can’t push to ${path}. Sign in with an account that can edit ${name}’s branch.`,
    elsewhere: ({ name, branch, path, pushes }: Attach) =>
      `${name}’s branch, ${branch}, is on ${path}, which this task doesn’t push to: it pushes to ${pushes}.`,
    followed: ({ name, task }: Attach) => `Task ${task} follows ${name} already. Abandon it first, or leave ${name} to it.`,
    sent_to: ({ name, task }: Attach) => `Task ${task}’s work goes to ${name}. Abandon it first, or leave ${name} to it.`,
    unfetched: ({ name, branch, path }: Attach) => `Althar couldn’t fetch ${name}’s branch, ${branch}, from ${path}.`,
    branch_taken: ({ name, branch }: Attach) =>
      `A branch called ${branch} is in its repository already, from before. Delete or rename it, then attach ${name}.`,
    lead_working: ({ name }: Attach) => `Its lead is at work in its worktree. Stop it, or wait for its turn to end, then attach ${name}.`,
    uncommitted: ({ name, files }: Attach) =>
      `What isn’t committed in its worktree would be lost: ${files}. Commit it or drop it, then attach ${name}.`,
    conflicts: ({ name, files }: Attach) =>
      `The task’s own commits conflict with ${name}’s head in ${files}, so its branch stays as it was.`,
    unknown: () => undefined,
  },

  reviewRefused: {
    link_unconnected: () =>
      'Althar isn’t connected to where that link points, so it can’t read the pull request. The person connects its host in Settings.',
    not_a_pull_request: () => 'That link isn’t a pull request.',
    other_repository: ({ path }: Review) => `That pull request is on ${path}, which isn’t one of the project’s repositories.`,
    no_number: () => 'Give the pull request’s link, or its number: #123.',
    repository_unconnected: () => 'The project’s repository isn’t on a host Althar is connected to. The person connects it in Settings.',
    several: ({ repositories: has }: Review) =>
      `Several of the project’s repositories are on a connected host (${has.join(', ')}): give the pull request’s link.`,
    not_there: () => 'That pull request isn’t there, or Althar’s sign-in can’t see it.',
    host_said: ({ said }: Review) => `The host said: ${said}`,
    unsupported: () => 'This host does not support reviews through its adapter.',
    closed: ({ name, state }: Review) => `That ${name} is ${state}, so there’s nothing to review.`,
    unfetched: ({ name, said }: Review) => `Althar couldn’t fetch the ${name}’s code (${said}). Try again, or tell the person.`,
    head_moved: ({ name }: Review) => `The ${name}'s head moved while fetching it. Read the current change and start its review again.`,
    no_agent: () => 'Althar has no such agent.',
    settled: () => 'That task is settled: start a review of its own instead.',
    nothing_to_run: () => 'This task reviews no pull request, so there’s nothing to run.',
    copy_elsewhere: () => 'The pull request’s copy isn’t on this computer, so it can’t run here.',
    nothing_runs: () => 'This task reviews no pull request, so nothing of it runs.',
    unknown: () => undefined,
  },

  /** Why it can't run as asked; what names the workspace's computer, and what a worker or a fetch said, the workspace says. */
  launchRefused: {
    no_repository_named: ({ repository, repositories: has, inTask }: Launch) =>
      `There's no repository called ${repository} ${inTask ? 'in the task' : 'in the project'}. Its repositories: ${has.join(', ') || 'none'}.`,
    branch_in_worktree: () => 'A branch runs in a copy of its own, not in a task’s worktree.',
    aside: () => 'An aside doesn’t run the project: nothing is installed in its copy, so it answers fast. Make it a task to run it.',
    task_not_here: () => 'The task has no worktree here to run.',
    runnable_gone: () => 'The project has nothing like that to run any more.',
    task_repository_not_here: () => 'The task has no worktree of its repository here to run it in.',
    no_way_to_run: ({ repositories: asked, on }: Launch) =>
      `Althar can't tell how ${asked.join(' or ')} runs${on === undefined ? '' : ` on ${on}`}: it has no dev, start or serve script, Procfile or Makefile target. Ask the coordinator to keep how it runs.`,
    worker_old: ({ worker }: Launch) => `This workspace can’t run commands on ${worker}: update Althar here.`,
    worker_taken: ({ worker }: Launch) =>
      `${worker} took another task just now, and its release works on one task at a time. Update it to run tasks side by side, or run this once that’s done.`,
    project_removed: () => 'This project has been removed.',
    other_repository: ({ runnable, repository }: Launch) =>
      `${runnable} runs in another repository than ${repository}, so it can't run on its branch or pull request.`,
    which_repository: ({ repositories: has }: Launch) => `Say which repository it runs, as repository: ${has.join(', ')}.`,
    which_repository_in: ({ repositories: has }: Launch) => `Say which repository it runs in, as repository: ${has.join(', ')}.`,
    preview_stopped: () => 'This preview isn’t running now.',
    /** `port` is where the run’s app should listen. */
    preview_unreached: (port: number) =>
      `The worker couldn’t reach the app on port ${port}. Check that the run listens there, on localhost or every address.`,
    worker_no_task: ({ worker }: Launch) =>
      `It runs on ${worker} for no task, where no terminal opens from here. Its output is in its run.`,
    no_worktree_for_worker: () => 'The task has no worktree on this computer to open on its worker.',
    worker_no_terminals: ({ worker }: Launch) => `This workspace can’t open terminals on ${worker}: update Althar here.`,
    project_off_computer: () => 'The project has no repository on this computer.',
    task_off_computer: () => 'The task has no worktree on this computer.',
  },

  /** What waits on the person, by kind, in the words every place uses for it (docs/glossary.md): one word a kind. */
  waiting: {
    /** A call asking whether an agent may do something. */
    permission: 'Permission',
    /** A call for a step that can't go on without the person. */
    stuck: 'Stuck',
    /** A lead that ended its turn to wait for the person's answer. */
    waiting: 'Waiting on you',
    /** A question an agent asks the person. */
    question: 'Question',
    /** What Althar asks before a Local task takes the person's checkout (ADR-091). */
    checkout: 'Local',
    /** A call for a step a usage limit stopped, which the person moves on or holds for the reset. */
    limit: 'Out of usage',
    /** Work done, waiting to be accepted. */
    ready: 'Ready to accept',
    /** A change its lead finished with nothing on its branch and no pull request: nothing to accept; the person settles it, answers, or discards it. */
    nothingBuilt: 'Nothing built',
    /** Work done with commits after its last pull request, in none yet: a new pull request is the person's to open. */
    unshipped: 'Ready for a new pull request',
    /** A review of someone else's pull request, drafted, waiting to be posted. */
    drafted: 'Review drafted',
    /** A task that isn't a change, its lead done: the person settles it (Done) or keeps it for later. */
    finished: 'Finished',
    /** What the person's turns with its lead committed waits on its branch for Ship (a task is a conversation plus parts). */
    notShipped: 'Not shipped',
    /** Its lead answered the person, who hasn't read it yet: it waits in Needs you until they open it. */
    replied: 'Replied',
    /** A task whose lead stopped with no agent on it: held Up next until the person resumes it. */
    stopped: 'Stopped',
    /** A plan waiting for another task that was abandoned (tasks wait for their blockers): the person starts it anyway, reopens that one, or stops waiting. */
    abandoned: 'Blocker abandoned',
    /** Issues its lead drafted, for the person to file. */
    issues: 'Issues to file',
    /** Changes its lead proposed to its issue, for the person to apply. */
    issueChanges: 'Issue changes to apply',
  },

  /** A ready change's word, where it isn't plainly ready to accept. */
  ready: {
    /** A conflict its lead couldn't resolve, or that wasn't asked of it, or the checks on the merge it couldn't fix: the person's now. */
    mergeConflict: 'Merge conflict',
    /**
     * A pull request with a conflict or a failed check in its way, or a change whose lead's last work on its worker hasn't
     * come back: not yet ready to accept.
     */
    blocked: 'Not ready to accept',
    /** A conflict the commits waiting to be pushed resolve: ready once the person pushes them. */
    readyOnPush: 'Ready once pushed',
    /**
     * Its checks still run after Althar gave up waiting on them (they ran too long, or it can't read them), with no merge of
     * the person's carrying it: what they are asked is to look at them. Checks merely running are never the person's: the
     * task is under way, and with a merge asked for, Althar merges it once they pass.
     */
    checksStuck: 'Look at its checks',
    /** Its checks run on what is up, and commits only the person pushes wait here: pushing them is what is asked. */
    toPush: 'Push its commits',
  },

  /** What a review after a merge found, in a word: how many. */
  found: (n: number) => `Review found ${n}`,

  /**
   * The body of a notification of what needs the person (attention/nudges.ts), each sentence by what it places. A question
   * or a reason is the agent's own words, as it asked; a summary its lead's, as it said it.
   */
  nudges: {
    /** A step, as a notification that it is stuck names it. */
    steps: { implement: 'Implement', review: 'Review', settle: 'Settling the review', publish: 'Opening the pull request' },
    /** Where a step was as its agent ran out of usage; the pull request's opening says none. */
    during: {
      implement: 'while working on the task',
      settle: 'while fixing what the review found',
      review: 'during the review',
      publish: '',
    },
    usage: (agent: string, during: string) => `Needs you: ${agent} ran out of usage${during === '' ? '' : ` ${during}`}`,
    stuck: (step: string) => `Needs you: ${step} is stuck`,
    /** A lead's question, as it waits on the answer; empty where it asked nothing in words. */
    waiting: (asked: string) => (asked === '' ? 'Needs you: A step waits on your answer' : `Needs you: ${asked}`),
    /** An agent's question, and how many more it asks with it. */
    question: (asked: string, more: number) => (asked === '' ? 'Question' : `Question: ${asked}${more > 0 ? ` (and ${more} more)` : ''}`),
    /** A command an agent asks to run, by its program alone: its arguments may hold a secret. */
    command: (program: string) => `Needs you: ${program}`,
    /** Why an agent asks first, in its words; empty where it gave none. */
    reason: (reason: string) => (reason === '' ? 'Needs you: An agent asks first' : `Needs you: ${reason}`),
    /** Issues a lead drafted to file, else changes it proposed to its issue. */
    issues: (drafts: number, changes: number) =>
      drafts > 0
        ? plural(drafts, { one: 'An issue to file', other: `${drafts} issues to file` })
        : plural(changes, { one: 'An issue change to apply', other: `${changes} issue changes to apply` }),
    /** A task a plan waits for was abandoned: its title, where it is known. */
    abandoned: (title: string | undefined) => `${title ?? 'A task it waits for'} was abandoned`,
    /** A task ready, with the first line of what its lead said it did; empty where it said nothing. */
    ready: (said: string) => (said === '' ? 'Ready to look at' : `Ready: ${said}`),
    /** A review drafted of someone's pull request. */
    drafted: (number: number, author: string) => `Review drafted: #${number} by ${author}`,
  },

  /** When an automation runs, as its card and page say it. */
  schedule: {
    /** A day of the week, as ISO numbers it: 1 is Monday, 7 is Sunday. */
    days: { 1: 'Monday', 2: 'Tuesday', 3: 'Wednesday', 4: 'Thursday', 5: 'Friday', 6: 'Saturday', 7: 'Sunday' },
    everyDay: 'Every day',
    everyWeekday: 'Every weekday',
    everyWeekend: 'Every weekend',
    /** Every one of the days named: Every Friday, Every Monday and Thursday. */
    every: (days: ReadonlyArray<string>) => `Every ${list(days)}`,
    everyNight: 'Every night',
    everyHour: 'Every hour',
    /** `minute` is two digits: 05. */
    everyHourAt: (minute: string) => `Every hour at :${minute}`,
    /** Monthly, on the day `on` says (the 1st, the last day, the first Monday) at a time of day: Monthly, on the 1st at 9:00. */
    monthly: (on: string, time: string) => `Monthly, on ${on} at ${time}`,
    /** A day of the month as a number says it: 1st, 2nd, 3rd, 11th, 22nd. */
    ordinal: (n: number) => {
      const tail = n % 100
      const suffix = tail >= 11 && tail <= 13 ? 'th' : (({ 1: 'st', 2: 'nd', 3: 'rd' } as Record<number, string>)[n % 10] ?? 'th')
      return `${n}${suffix}`
    },
    theDay: (ordinal: string) => `the ${ordinal}`,
    theLastDay: 'the last day',
    /** The nth weekday of a month, `nth` one of the below and `day` a weekday's name: the first Monday. */
    theNth: (nth: string, day: string) => `the ${nth} ${day}`,
    /** Which of a month's weekdays: the 1st to the 4th, and the last (-1). */
    nths: { 1: 'first', 2: 'second', 3: 'third', 4: 'fourth', [-1]: 'last' },
    /** `when` is one of the above, `time` a time of day: Every weekday at 9:00. */
    at: (when: string, time: string) => `${when} at ${time}`,
    /** Not at a time: as something happens, each event by its kind (`AutomationEvent`). */
    on: {
      pullRequestOpened: 'When a pull request opens',
      reviewRequested: 'When someone asks for my review',
      pullRequestPushed: 'When a pull request gets new commits',
      checksFailed: 'When a pull request’s checks fail',
      pullRequestConflicted: 'When a pull request has conflicts',
      pullRequestApproved: 'When a pull request is approved',
      changesRequested: 'When a reviewer asks for changes',
      pullRequestCommented: 'When someone comments on a pull request',
      mentioned: 'When someone mentions me',
      pullRequestMerged: 'When a pull request merges',
      pullRequestClosed: 'When a pull request closes unmerged',
      branchPushed: 'When the default branch gets new commits',
      branchChecksFailed: 'When the default branch’s checks fail',
      issueOpened: 'When an issue opens',
      issueAssigned: 'When an issue is assigned to me',
    },
    /** An issue comes to have the label named, or one that contains it, or matches it as a pattern. */
    issueLabeled: (label: string, match: 'is' | 'contains' | 'matches') =>
      match === 'is'
        ? `When an issue is labelled “${label}”`
        : match === 'contains'
          ? `When an issue gets a label that contains “${label}”`
          : `When an issue gets a label that matches /${label}/`,
    /** An event and what narrows it, each a filter in words: When a pull request opens, if its title contains “fix”. */
    only: (event: string, filters: ReadonlyArray<string>) => `${event}, if ${list(filters)}`,
    /** A filter: what it reads, then how it compares. */
    filter: (field: string, compared: string) => `${field} ${compared}`,
    /** What a filter reads, by its field (`FilterField`). */
    fields: {
      title: 'its title',
      author: 'its author',
      source: 'its branch',
      target: 'the branch it goes into',
      check: 'a failed check',
      comment: 'the comment',
      commenter: 'who commented',
      label: 'its label',
    },
    /** How it compares, by its match (`FilterMatch`). */
    matches: {
      contains: (value: string) => `contains “${value}”`,
      excludes: (value: string) => `doesn’t contain “${value}”`,
      is: (value: string) => `is “${value}”`,
      isNot: (value: string) => `isn’t “${value}”`,
      matches: (value: string) => `matches /${value}/`,
    },
    /** The schedule inside a sentence, after “runs”: every weekday at 9:00. */
    inLine: (said: string) => `${said.charAt(0).toLowerCase()}${said.slice(1)}`,
  },

  /** Where a screenshot in a task's collection is from. */
  screenshotNote: {
    needsRefresh: 'Needs a new capture',
    earlier: 'From an earlier update',
  },

  /** An agent's own default model, by the agent's name. */
  agentDefault: (agent: string) => `${agent} default`,

  /** Each kind of request a rule keeps, as it follows "Always allow". */
  ruleKinds: {
    'default-branch': 'pushes to the default branch',
    'force-push': 'force pushes',
    'many-branches': 'pushes of every branch, tags or a pattern of branches',
    'delete-branch': 'deleting branches that aren’t the task’s',
    deploy: 'deploying and publishing',
    outside: 'writing outside the task’s worktree',
    speak: 'posting for you',
  },
}
