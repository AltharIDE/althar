/* A task’s thread and its Graph face (features/task/thread, graph). */

import { formats } from '../../../formats'

const { number, plural } = formats('en-GB')

const notes = (n: number) => plural(n, { one: '1 note', other: `${number(n)} notes` })

/** The Graph face, as the task's rounds of work make it (graph/graph.ts). */
const graph = {
  label: { settle: 'Settle', publish: 'Pull request' },
  review: (n: number) => `Review ${number(n)}`,
  by: {
    asked: 'You asked',
    followedUp: 'You followed up',
    relayed: 'From the coordinator',
    followUp: 'Follow-up',
    shipped: 'You shipped',
  },
  later: (minutes: number) => {
    if (minutes < 60) return `${number(minutes)}m later`
    if (minutes < 48 * 60) return `${number(Math.round(minutes / 60))}h later`
    const days = Math.round(minutes / 1440)
    return plural(days, { one: '1 day later', other: `${number(days)} days later` })
  },
  added: (labels: ReadonlyArray<string>) => `${labels.join(' and ')} added`,
  corner: {
    next: 'next',
    added: 'added',
    asks: 'asks you',
    stuck: 'stuck',
    proposed: 'your say',
    held: 'waits for an agent',
    limit: 'at its limit',
  },
  /** A helper that didn't end with its result, at its corner's side. */
  helper: { stopped: 'Stopped', failed: 'Couldn’t go on' },
  outcome: {
    passed: (count: number) => (count === 0 ? 'Passed' : `Passed · ${notes(count)}`),
    findings: (n: number) => plural(n, { one: '1 finding', other: `${number(n)} findings` }),
    settled: (n: number) => `${number(n)} settled`,
    /** Its pull request by name, as a draft or merged. */
    change: (draft: boolean, name: string, merged: boolean) => (merged ? `${name} merged` : draft ? `Draft ${name}` : name),
    permission: 'A command to allow',
    question: 'A question for you',
    stuck: 'Needs you',
  },
}

/** A step's popover on the Graph face (graph/GraphFace.tsx). */
const graphFace = {
  show: 'Show in the conversation',
  question: 'Waiting for your answer.',
  now: (took: string | undefined) => (took === undefined ? 'At work.' : `At work for ${took}.`),
  held: 'Waiting for a free agent.',
  limit: 'Waiting for usage to reset.',
  next: 'Not started.',
  added: 'Added to the plan.',
  stopped: 'Stopped.',
  proposed: 'Proposed, waiting for you.',
  waiting: 'Waiting for you.',
  done: 'Done.',
  dismiss: 'Dismiss',
}

/** A step of the work's row (a task is a conversation plus parts): its stamp, and the whole of it on hover. */
const workStep = {
  newChange: 'New change',
  shipped: 'Shipped',
  merged: 'Merged',
  joined: 'Kept together',
  dropped: 'Dropped',
  helper: 'Helper',
  seeWork: 'See its work',
  hideWork: 'Hide its work',
  keepTogether: 'Keep them together',
  dropIt: 'Drop it',
  whole: (name: string, branch: string, toward: string | null) =>
    `New change · ${name}, on ${branch}${toward === null ? '' : `, into ${toward}`}`,
  waits: (name: string) => `, waits for ${name} to merge`,
  /** A row on hover, after its stamp: which change or helper, and its branch. */
  titled: (stamp: string, name: string, branch: string) => `${stamp} · ${name}, ${branch}`,
  /** A helper's row: who it is, and where it works. */
  helperRow: <T>(name: T, branch: string) => [name, ', ', branch],
  /** A change shipped or merged, by name and branch. */
  changeRow: <T>(name: T, branch: T) => [name, ', ', branch],
  /** A change kept together with another, onto its branch. */
  joinedRow: <T>(name: T, branch: T) => [name, ', onto ', branch],
  /** A change dropped: its branch is kept. */
  droppedRow: <T>(name: T, branch: T) => [name, ', its branch stays: ', branch],
  /** A change started: its branch, what it works toward where that isn't the task's, and what it waits for. */
  newRow: <T>(name: T, branch: T, toward: T | null, waits: string | null) => [
    name,
    ', on ',
    branch,
    ...(toward === null ? [] : [', into ', toward]),
    ...(waits === null ? [] : [waits]),
  ],
}

/** The thread in rounds (thread/TaskThread.tsx). */
const taskThread = {
  /** A task this task's lead started, before its title, which opens it. */
  started: <T>(title: T) => ['Started ', title],
}

/** A small change's card (thread/SmallChangeOf.tsx). */
const smallChange = {
  failed: (why: string) => `That didn’t go through. ${why}`,
  /** Its review stop, where it reads before Ship. */
  fullTask: 'Small change',
  beforeMerge: 'Review before Ship',
  stopped: 'Review stopped',
  clear: 'Reviewed before Ship',
  /** What it does, under its route: with its lead, and its reviewer where it has one. */
  explain: {
    noReviewer: <T>(lead: T) => ['Starts at once on ', lead, ', with no countdown and no reviewer configured.'],
    beforeShip: <T>(lead: T, reviewer: T) => ['Starts at once on ', lead, '. ', reviewer, ' reads the change before Ship.'],
    fullTask: <T>(reviewer: T) => ['Made a full task: ', reviewer, ' reads it before it merges.'],
    noReview: <T>(lead: T) => ['Starts at once on ', lead, ', with no plan, and no review after it merges.'],
    /** `all`: whether everything the review finds comes back, or only something major. */
    after: <T>(lead: T, reviewer: T, all: boolean) => [
      'Starts at once on ',
      lead,
      ', with no plan. You merge it; ',
      reviewer,
      ` then reads what merged, and ${all ? 'what it finds comes back here' : 'only something major comes back here'}.`,
    ],
  },
}

/** What a review task's lead can reach, in the sentence under its header (thread/ReviewCard.tsx). */
const reach = {
  reads: (author: string) => `Reads ${author}’s branch`,
  readsMeans: 'A copy of the pull request’s head, which the agent can’t change.',
  runs: 'runs nothing of it',
  runsMeans: 'No install, build, tests or scripts. Commands that only look are allowed.',
  runsSafely: 'runs it safely, offline',
  runsSafelyMeans:
    'Its packages installed from the lockfile with install scripts off, from the registries its base branch names. Its tests and app run in the sandbox, with no network.',
  runsTrusted: 'runs it as your team’s code',
  runsTrustedMeans: 'Set up with the repository’s setup and files, install scripts and the network.',
  /** Run it, the person's word: how far to trust the pull request's code. */
  runSafely: 'Run safely',
  trustFully: 'Trust fully',
  runIt: 'Run it',
  stopRunning: 'Stop running it',
  offline: 'no network',
  offlineMeans: (source: string) =>
    `From outside the team. The agent sees its code, and its description, checks and comments on ${source}.`,
  posts: 'posts nothing until you do',
  postsMeans: (source: string) => `Nothing reaches ${source} until you post the draft.`,
  postsItself: 'posts once drafted',
  postsItselfMeans: (source: string) => `Your team’s reviews post on ${source} once drafted. Change it in Settings.`,
}

/** A review task's draft, in its thread (thread/ReviewCard.tsx). */
const reviewCard = {
  /** The pull request it reviews, by its number as its host writes it. */
  key: (number: string) => `PR ${number}`,
}

/** What goes on behind a task, on the chip over its composer (thread/behind.ts). */
const behind = {
  /** What listening to a pull request hears. */
  listensFor: 'review comments and checks',
  /** What it listens to is only ever its pull requests, so the chip counts them as such. */
  sources: (n: number) => plural(n, { one: '1 pull request', other: `${number(n)} pull requests` }),
  /** What was heard, in a line: dana commented on PR #12, Checks passed on PR #12. */
  heard: (from: string | null, verb: string, where: string | null) => [from, verb, where].filter((part) => part !== null).join(' '),
}

/** A helper's work, under its row (thread/HelperWork.tsx). */
const helperWork = {
  loading: 'Reading its work…',
  nothing: 'Nothing yet: it is starting.',
  failed: 'Its work couldn’t be read.',
  ran: (title: string) => `Ran ${title}`,
  label: 'Its work',
}

/** Auto's line on moving the lead to a lighter model (thread/ModelMoveOf.tsx). */
const modelMove = {
  failed: (why: string) => `That didn’t go through. ${why}`,
}

/** One repository's review instructions, in the line that says what a review went by. */
interface Instructed<T> {
  /** The repository's name, where the review read several. */
  readonly whose: string | null
  readonly files: ReadonlyArray<T>
  readonly branch: T
}

const whose = (repository: string) => `${repository}’s `

/** What a review and Althar's publishing reported (thread/Reports.tsx). */
const reports = {
  /** A pull request the task opened, or a branch it pushed, where Althar's report doesn't say. */
  opened: (name: string) => `Opened ${name}.`,
  pushed: 'Pushed the branch.',
  /** A review after a merge, in the same task: which pull request it read. */
  afterMerge: (words: string) => `Reviewed what ${words} merged.`,
  /** Its findings, none blocking or major, stay in the thread: nothing comes back to the person. */
  kept: 'None major',
  /**
   * The repository's own instructions for its reviewers, given with the review's brief: each repository's files and the
   * branch they came from, and the one file too long to give whole, where one was.
   */
  reviewedWith: <T>(repositories: ReadonlyArray<Instructed<T>>, cut: { readonly whose: string | null; readonly path: T } | null) => [
    'Reviewed with ',
    ...repositories.flatMap((repository, index) => [
      ...(index === 0 ? [] : [index === repositories.length - 1 ? ', and ' : ', ']),
      ...(repository.whose === null ? [] : [whose(repository.whose)]),
      ...repository.files.flatMap((file, at) => (at > 0 ? [' and ', file] : [file])),
      ' from ',
      repository.branch,
    ]),
    '.',
    ...(cut === null
      ? []
      : [' Only the start of ', ...(cut.whose === null ? [] : [whose(cut.whose)]), cut.path, ' was given: it’s too long.']),
  ],
}

/** What became of a review's findings, on its line (thread/reviewOutcomes.ts). */
const reviewOutcomes = {
  fixed: (n: number) => `${number(n)} fixed`,
  declined: (n: number) => `${number(n)} declined`,
  open: (n: number) => `${number(n)} open`,
  all: (outcomes: ReadonlyArray<string>) => outcomes.join(', '),
}

/** The tasks a lead started, as one of the task's parts (thread/Started.tsx). */
const started = {
  name: 'Tasks it started',
  /** Where they stand, in a few words: working, merged. */
  stands: (words: ReadonlyArray<string>) => words.join(', '),
}

/** Undoing a turn (thread/useTurnUndo.tsx). */
const turnUndo = {
  restored: 'Files and conversation restored.',
  noRoom: 'Make room in the draft for the messages’ attachments, then try again.',
}

/** What a command the lead left running has printed (thread/BackgroundOutput.tsx). */
const backgroundOutput = {
  close: 'Close',
  title: (name: string) => `Output of ${name}`,
}

/** A task's use of this computer (thread/ComputerUse.tsx). */
const computerUse = {
  changed: 'The computer session changed. Check its current state and try again.',
  unreached: 'Althar could not reach the computer session.',
  takingOver: 'Taking over…',
  resuming: 'Resuming…',
  stopping: 'Stopping…',
}

/**
 * A notice the runtime marks with a key, so the window says it in the language in use. The English kept on the notice
 * is what an older window, and a key it doesn't know, still show.
 */
const notices = {
  /** The task ends on its branch, and there is no code host to open a pull request on. */
  endsOnBranch: 'The task ends on its branch.',
  /** The task ends on its branch because `host` isn't connected. */
  endsOnBranchHost: (host: string) => `The task ends on its branch: ${host} isn't connected.`,
  /** How the pull request can still open, once `host` is connected. */
  connectHost: (host: string) => `Connect ${host} from the project, then open the pull request.`,
  /**
   * The person's MCP servers a lead started without on `worker`, a computer of theirs that runs tasks (Settings ›
   * Computers): one by its name, or how many. A quiet line, said once; `mcpWhy` says why for each.
   */
  mcpLeftOut: (count: number, server: string, worker: string) =>
    plural(count, { one: `${server} isn’t on ${worker}.`, other: `${number(count)} of its MCP servers aren’t on ${worker}.` }),
  /** Why the MCP server `server` isn't on `worker`, under that line. */
  mcpWhy: {
    /** The worker's release is older than the person's own servers running there. */
    update: (server: string, worker: string) => `Update ${worker} to give its leads ${server}.`,
    /** The program the server starts (`npx`, `docker`) isn't on the worker, and isn't one Althar installs there. */
    missing: (server: string, worker: string, program: string) => `${server} starts ${program}, which isn’t installed on ${worker}.`,
    /** The worker was asked for the program just now: it is still finding it, or installing it. */
    checking: (server: string, worker: string, program: string) => `${worker} is still getting ${program} ready for ${server}.`,
    /** A server at an address the workspace couldn't pass on to the worker. */
    unreachable: (server: string, worker: string) => `${server} can’t be reached from ${worker}.`,
    /** A repository's own server, which starts in the project's checkout on the workspace's computer. */
    checkout: (server: string, worker: string) => `${server} runs from the project’s own checkout, which ${worker} doesn’t have.`,
  },
}

export const thread = {
  graph,
  graphFace,
  workStep,
  taskThread,
  smallChange,
  reach,
  reviewCard,
  behind,
  helperWork,
  modelMove,
  reports,
  reviewOutcomes,
  started,
  turnUndo,
  backgroundOutput,
  computerUse,
  notices,
}
