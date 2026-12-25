/* The thread and what stands in it (shared/thread, items, cards, calls). */

import { formats } from '../../../formats'

const { list, number, plural } = formats('en-GB')

/** A setup's line: the repository, whether it ran the setup kept for it, and what it took from the person's checkout. */
interface SetupShown {
  readonly kept: boolean
  readonly repository: string
  readonly cloned?: ReadonlyArray<string> | undefined
  readonly copied?: ReadonlyArray<string> | undefined
}

/** What a setup took from the person's checkout, after its line: " · cloned node_modules and .env from your checkout". */
const tookFrom = ({ cloned = [], copied = [] }: SetupShown) =>
  cloned.length === 0 && copied.length === 0
    ? ''
    : copied.length === 0
      ? ` · cloned ${list(cloned)} from your checkout`
      : cloned.length === 0
        ? ` · copied ${list(copied)} from your checkout`
        : ` · cloned ${list(cloned, 'unit')} and copied ${list(copied, 'unit')} from your checkout`

/** A thread's blocks, as they are worked out from its items (shared/thread/thread.ts). */
const blocksOf = {
  thinking: 'Thinking',
  /** A web search's row, while it runs or where it didn't go through: what it searched for. */
  web: (query: string) => (query === '' ? 'the web' : `the web for “${query}”`),
  /**
   * What a tool call does, in a word, before what it does it to: as it runs ("Running"), once done ("Ran"), and otherwise,
   * when it was declined, failed or stopped, the plain verb ("Run").
   */
  verbs: {
    read: { plain: 'Read', running: 'Reading', done: 'Read' },
    list: { plain: 'List', running: 'Listing', done: 'Listed' },
    search: { plain: 'Search', running: 'Searching', done: 'Searched' },
    edit: { plain: 'Edit', running: 'Editing', done: 'Edited' },
    create: { plain: 'Create', running: 'Creating', done: 'Created' },
    delete: { plain: 'Delete', running: 'Deleting', done: 'Deleted' },
    move: { plain: 'Move', running: 'Moving', done: 'Moved' },
    run: { plain: 'Run', running: 'Running', done: 'Ran' },
    think: { plain: 'Plan', running: 'Planning', done: 'Planned' },
    fetch: { plain: 'Fetch', running: 'Fetching', done: 'Fetched' },
    mcp: { plain: 'Call', running: 'Calling', done: 'Called' },
    agent: { plain: 'Start', running: 'Starting', done: 'Started' },
    pr: { plain: 'Open', running: 'Opening', done: 'Opened' },
    comment: { plain: 'Reply on', running: 'Replying on', done: 'Replied on' },
    push: { plain: 'Push', running: 'Pushing', done: 'Pushed' },
    skill: { plain: 'Load skill', running: 'Loading skill', done: 'Loaded skill' },
    other: { plain: 'Use', running: 'Using', done: 'Used' },
  },
  /** A row's verb, where a command only read a skill's file. */
  readSkillVerb: 'Read skill',
  /** The skills a row names. */
  skillNames: (names: ReadonlyArray<string>) => list(names, 'unit'),
  /** A running turn's one line: the verb of what it runs, and what it runs it on. */
  doing: (verb: string, target: string) => `${verb} ${target}`,
  /** Who refused a call, on its row. */
  refusedByRules: 'Althar’s rules',
  refusedByCoordinator: 'The coordinator',
  refusedWhy: (who: string, why: string) => `${who}: ${why}`,
}

/** A thread's blocks as they are drawn (shared/thread/ThreadBlocks.tsx). */
const threadBlocks = {
  /** Under a call the person's own rule refused: what the lead was told, and the way to the rules. */
  refused: (words: string) => `${words} The lead was told so.`,
  rules: 'Rules',
  /** Under a call to a server that was down: what it was, and the way in. */
  server: {
    'needs-auth': (agent: string, server: string) => `${agent} isn’t signed in to ${server}, so this didn’t go through.`,
    failed: (_agent: string, server: string) => `${server} didn’t start, so this didn’t go through.`,
    signIn: 'Sign in',
  },
  /** Who the lines under such a call name, where the agent isn't known. */
  theAgent: 'The agent',
  readSkill: (names: ReadonlyArray<string>) => `read skill ${list(names, 'unit')}`,
  /** A sub-agent's row, after what it was asked: its kind, where the agent says, and how many calls it has made. */
  subAgent: (type: string | undefined, calls: number) =>
    [type, calls === 0 ? null : plural(calls, { one: '1 call', other: `${number(calls)} calls` })].filter((one) => one != null).join(' · '),
  compaction: {
    /** A compaction's line, as it stands, with how far it took the context where Althar knows. */
    line: (status: 'in_progress' | 'completed' | 'failed' | 'cancelled', span: string | null, error: string | null) => {
      const words = {
        in_progress: 'Compacting context…',
        completed: 'Context compacted',
        failed: 'Couldn’t compact the context',
        cancelled: 'Compacting the context stopped',
      }[status]
      const after = status === 'completed' ? span : status === 'failed' ? error : null
      return after === null || after === '' ? words : `${words} · ${after}`
    },
  },
  /** Over a command shown as code. */
  shell: 'Shell',
  step: { implement: 'Implement', review: 'Review', settle: 'Settle', publish: 'Pull request' },
  pushed: 'Push',
  change: {
    draft: 'Draft',
    open: 'Open',
    merged: 'Merged',
    closed: 'Closed',
  },
  /** Between who and where, in a note of something heard from outside. */
  heard: {
    comment: 'commented on',
    approved: 'approved',
    changes_requested: 'asked for changes on',
    commented: 'reviewed',
    checksPassed: 'Checks passed on',
    checksFailed: (failed: number, total: number) =>
      failed === total ? 'Checks failed on' : `${number(failed)} of ${number(total)} checks failed on`,
    merged: 'Merged',
    closed: 'Closed',
    ready: 'Ready for review:',
  },
  /** The checks that failed: by name while there are two at most, else how many. */
  failing: (names: ReadonlyArray<string>) => (names.length > 2 ? `${number(names.length)} failed` : `Failed: ${list(names, 'unit')}`),
  /** Checks its host doesn't require that failed (#1117): nothing held back by them. */
  optional: (names: ReadonlyArray<string>) =>
    names.length > 2 ? `${number(names.length)} optional checks failed` : `Optional, failed: ${list(names, 'unit')}`,
  /** What a note of failed checks says: those that failed, then the optional ones. */
  checksSaid: (said: ReadonlyArray<string>) => said.join('. '),
  outsider: (from: string) => `Not passed to the lead: ${from} can’t write to the repository.`,
  passOn: 'Pass it on',
  /** A review or triage bot's words (code-hosts § Review and triage bots): passed to the lead as findings where the project trusts it, else not, with a way to. */
  bot: {
    heard: (name: string) => `Passed to the lead as findings from ${name}, to weigh.`,
    /** Its pull request is out of rounds: the findings wait for the person's answer, in Needs you. */
    held: (name: string) => `Not passed to the lead yet: ${name} found this after the rounds ran out. It waits for your answer.`,
    /** The lead took this finding already (by file and words, not by comment): it isn't sent again. */
    repeat: (name: string) => `The lead already took this finding from ${name}. It isn’t sent again.`,
    quiet: (name: string) => `The lead doesn’t hear ${name}: this project doesn’t trust it yet.`,
    trust: (name: string) => `Trust ${name}`,
    trusting: 'Trusting…',
    trusted: (name: string) => `Trusted. The lead hears what ${name} says from now on.`,
  },
  /**
   * Althar setting up a repository's worktree: installing the dependencies its lockfile names, or the setup kept for it.
   * As it runs and once it went through, the line goes on to say what it cloned from the person's checkout first (its
   * installed packages, and files a recorded setup copies) and what it copied byte by byte, where there was any.
   */
  setup: {
    running: (setup: SetupShown) =>
      `${setup.kept ? `Setting up ${setup.repository}…` : `Installing dependencies in ${setup.repository}…`}${tookFrom(setup)}`,
    done: (setup: SetupShown) =>
      `${setup.kept ? `Set up ${setup.repository}` : `Installed dependencies in ${setup.repository}`}${tookFrom(setup)}`,
    failed: (setup: { readonly kept: boolean; readonly repository: string }) =>
      `${setup.kept ? `Couldn’t set up ${setup.repository}` : `Couldn’t install dependencies in ${setup.repository}`}.`,
    /** Cut short before it ended: as Althar quit, or as a stop cut its lead's start short. It runs again as the folder next opens. */
    stopped: (setup: { readonly repository: string }) => `Setting up ${setup.repository} stopped before it finished.`,
    /** A recorded setup that ran, but couldn't copy files it names from the person's checkout. */
    missing: (setup: { readonly repository: string }, files: ReadonlyArray<string>) =>
      `Couldn’t copy ${list(files, 'unit')} into ${setup.repository}’s folder.`,
    timedOut: 'Timed out.',
  },
  /** What passing it on says to the lead, in the person's name: who did what, where, and what they said, quoted. */
  passed: (from: string, verb: string, where: string, text: string) =>
    `${from} ${verb} ${where}:\n\n${text
      .trim()
      .split('\n')
      .map((line) => `> ${line}`)
      .join('\n')}`,
}

/**
 * What Althar did between two messages, as one quiet line (shared/thread/lines). Each thing is a few words that start with
 * what happened, as they go one after another; `sentence` puts them together. `on` is what it was done to, each once: pull
 * requests (#1571), tags, names. It is empty where a line doesn't say.
 */
const systemLines = {
  /** The things a line says, in order, as one: "Queued #1571 and #1572, compacted the context". */
  sentence: (did: ReadonlyArray<string>) => {
    const said = list(did, 'unit')
    return `${said.charAt(0).toUpperCase()}${said.slice(1)}`
  },
  /** One thing on its own, with the one fact that goes with it: "Compacted the context · 412k → 38k tokens". */
  noted: (did: string, note: string) => `${did} · ${note}`,
  /** How often the same news came, one after the other: "Checks passed on #12 · 3×". */
  times: (n: number) => `${number(n)}×`,
  did: {
    lost: (on: ReadonlyArray<string>) => (on.length === 0 ? 'lost the connection' : `lost the connection to ${list(on)}`),
    retried: (on: ReadonlyArray<string>) => (on.length === 0 ? 'tried again' : `tried ${list(on)} again`),
    reconnected: () => 'reconnected',
    carriedOn: () => 'carried on',
    restarted: () => 'carried on after a restart',
    startedAgain: () => 'started again',
    compacted: () => 'compacted the context',
    compactingStopped: () => 'stopped compacting the context',
    compactingFailed: () => 'couldn’t compact the context',
    kept: (_on: ReadonlyArray<string>, times: number) => plural(times, { one: 'kept an errand', other: `kept ${number(times)} errands` }),
    queued: (on: ReadonlyArray<string>) => `queued ${list(on)}`,
    willMerge: (on: ReadonlyArray<string>) => `set ${list(on)} to merge`,
    merged: (on: ReadonlyArray<string>) => `merged ${list(on)}`,
    closed: (on: ReadonlyArray<string>) => `closed ${list(on)}`,
    ready: (on: ReadonlyArray<string>) => `marked ${list(on)} ready for review`,
    found: (on: ReadonlyArray<string>) => `found ${list(on)}`,
    followed: (on: ReadonlyArray<string>) => `followed ${list(on)}`,
    tagged: (on: ReadonlyArray<string>) => `pushed ${list(on)}`,
    pushed: (on: ReadonlyArray<string>) => `pushed ${list(on)}`,
    forcePushed: (on: ReadonlyArray<string>) => `force-pushed to ${list(on)}`,
    shipped: (on: ReadonlyArray<string>) => `shipped to ${list(on)}`,
    approvedRun: (on: ReadonlyArray<string>) => `approved the run on ${list(on)}`,
    published: (on: ReadonlyArray<string>) => `published ${list(on)}`,
    checksPassed: (on: ReadonlyArray<string>) => `checks passed on ${list(on)}`,
    checksFailed: (on: ReadonlyArray<string>) => `checks failed on ${list(on)}`,
    checksTaken: () => 'gave the failed checks to the lead',
    checksFixed: () => 'pushed a fix for the checks',
    conflicted: (on: ReadonlyArray<string>) => (on.length === 0 ? 'hit a conflict' : `hit a conflict on ${list(on)}`),
    resolved: () => 'resolved the conflict',
    model: (on: ReadonlyArray<string>) => `changed the model to ${list(on)}`,
    effort: (on: ReadonlyArray<string>) => `changed the effort to ${list(on)}`,
    setting: (on: ReadonlyArray<string>) => `changed ${list(on)}`,
  },
  /** What goes on now, at the line's end. */
  compacting: 'Compacting the context',
  /** Who did it on the code host: "ana merged PR #12." Null where the host doesn't say. */
  arrived: {
    merged: (who: string | null, where: string) => (who === null ? `Merged ${where}.` : `${who} merged ${where}.`),
    closed: (who: string | null, where: string) => (who === null ? `Closed ${where}.` : `${who} closed ${where}.`),
    ready: (who: string | null, where: string) =>
      who === null ? `${where} is ready for review.` : `${who} marked ${where} ready for review.`,
  },
}

/** A task's thread in rounds (shared/thread/rounds.ts). */
const rounds = {
  /** What a stretch of work did, counted: each of these, then `counts` joins them. */
  loadedSkills: (n: number) => `loaded ${plural(n, { one: '1 skill', other: `${number(n)} skills` })}`,
  readSkills: (n: number) => `read ${plural(n, { one: '1 skill', other: `${number(n)} skills` })}`,
  edited: (n: number) => `edited ${plural(n, { one: '1 file', other: `${number(n)} files` })}`,
  read: (n: number) => `read ${plural(n, { one: '1 file', other: `${number(n)} files` })}`,
  lookedAt: (n: number) => `looked at ${plural(n, { one: '1 screenshot', other: `${number(n)} screenshots` })}`,
  ran: (n: number) => `ran ${plural(n, { one: '1 command', other: `${number(n)} commands` })}`,
  counts: (counted: ReadonlyArray<string>) => list(counted, 'unit'),
  /** In a line of Althar's, in place of a list of files. */
  inFiles: (n: number) => `, in ${plural(n, { one: '1 file', other: `${number(n)} files` })}`,
}

/** Where a turn's time went (shared/thread/turnTime.ts). */
const turnTime = {
  seconds: (seconds: number) => `${seconds}s`,
  minutes: (minutes: number, seconds: number) => `${minutes}m ${seconds}s`,
  hours: (hours: number, minutes: number) => `${number(hours)}h ${minutes}m`,
  /** Each part of the time, after how long it took. */
  place: (time: string) => `${time} waiting for a place`,
  handover: (time: string) => `${time} handing over`,
  starting: (time: string) => `${time} starting`,
  thinking: (time: string) => `${time} thinking and writing`,
  tools: (time: string) => `${time} running tools`,
  /** Where its commits went: the first change says they are commits, the rest only how many. */
  commitsTo: (commits: number, name: string) => `${plural(commits, { one: '1 commit', other: `${number(commits)} commits` })} to ${name}`,
  moreTo: (commits: number, name: string) => `${number(commits)} to ${name}`,
  went: (changes: ReadonlyArray<string>) => list(changes, 'unit'),
}

/** A command's output in its tool call (shared/thread/CommandOutput.tsx). */
const commandOutput = {
  notKept: 'Output not kept.',
}

/** The line at the top of a thread while earlier turns are read (shared/thread/EarlierTurns.tsx). */
const earlierTurns = {
  retry: 'Retry',
  loading: 'Loading…',
}

/** What the project's rules let through in a turn (shared/thread/RuleReceipt.tsx). */
const ruleReceipt = {
  count: (n: number) => plural(n, { one: 'Allowed 1 request', other: `Allowed ${number(n)} requests` }),
  who: (project: string) => (project === '' ? 'by the project’s rules' : `by ${project}’s rules`),
}

/** An agent's change to a setting (shared/thread/SettingChangeOf.tsx). */
const settingChangeOf = {
  failed: (why: string) => `That didn’t go through. ${why}`,
}

/** The coordinator's signature on its turns (shared/thread/signed.tsx). */
const signed = {
  coordinator: 'Coordinator',
}

/** What a thread's screen offers the parts in it (shared/thread/ThreadHost.tsx). */
const threadHost = {
  /** After a link in a message, said to a screen reader. */
  beside: '(opens beside the conversation)',
  outside: '(opens in your browser)',
  unsaved: 'This picture can’t be saved.',
}

/** The ways out of an agent's turn that failed (shared/thread/WayOut.tsx). */
const wayOut = {
  signIn: 'Sign in again',
  compact: 'Compact',
  tryAgain: 'Try again',
}

/** Files and folders sent with a message (shared/items/files.ts). */
const files = {
  tooLarge: (name: string, megabytes: number) => `${name} is larger than ${number(megabytes)} MB, so it can’t be sent.`,
  tooManyFiles: (name: string, most: number) => `${name} holds more than ${number(most)} files, so it can’t be sent.`,
  unreadable: (name: string) => `Althar couldn’t read ${name}.`,
  elsewhere: (name: string) => `${name} wasn’t added: a message to a workspace on another computer carries pictures, not files, for now.`,
  tooMany: (most: number) => `A message can carry at most ${number(most)} files and folders.`,
  /** A queued message taken back to edit whose files wouldn't fit beside those waiting: it stays in the queue. */
  noRoom: (most: number) =>
    `Its files don’t fit beside these: a message can carry at most ${number(most)} files and folders. Remove some first.`,
  stillReading: 'The files are still being read. Send again in a moment.',
  /** What a folder holds, beside its size. */
  entries: (n: number) => plural(n, { one: '1 file', other: `${number(n)} files` }),
}

/** What a turn hands back (shared/items/handed.ts). */
const handed = {
  picture: (n: number) => `Image ${n}`,
  size: (width: number, height: number) => `${width} × ${height}`,
  unkept: {
    too_large: 'Not kept: larger than 20 MB',
    unsupported: 'Not kept: unsupported image',
    unkept: 'Not kept',
  },
  /** A file's kind, by the end of its name. */
  kinds: {
    md: 'Markdown',
    markdown: 'Markdown',
    mdx: 'MDX',
    csv: 'CSV',
    tsv: 'TSV',
    json: 'JSON',
    txt: 'Text',
    pdf: 'PDF',
    docx: 'Word',
    xlsx: 'Excel',
    pptx: 'PowerPoint',
    ipynb: 'Notebook',
    html: 'HTML',
  } as Readonly<Record<string, string>>,
  file: 'File',
  /** A size in bytes, kilobytes or megabytes. */
  bytes: (bytes: number) => `${bytes} B`,
  kilobytes: (kilobytes: number) => `${kilobytes} KB`,
  megabytes: (megabytes: number) => `${megabytes.toFixed(1)} MB`,
}

/** Images sent with a message (shared/items/images.ts). */
const images = {
  pasted: 'Pasted image',
  unsupported: (name: string) => `${name} isn’t a PNG, JPEG, GIF or WebP image, so it can’t be sent.`,
  tooLarge: (name: string) => `${name} is too large to send, even made smaller.`,
  unreadable: (name: string) => `Althar couldn’t read ${name}.`,
  tooMany: (most: number) => `A message can carry at most ${number(most)} images.`,
  /** A queued message taken back to edit whose images wouldn't fit beside those waiting: it stays in the queue. */
  noRoom: (most: number) => `Its images don’t fit beside these: a message can carry at most ${number(most)} images. Remove some first.`,
  /** Images dropped for an agent that says it doesn't take them. */
  refused: (agent: string) => `${agent} doesn’t take images.`,
  /** Images waiting for an agent picked since, which doesn't take them. */
  blocked: (agent: string) => `${agent} doesn’t take images. Remove them to send this, or pick an agent that does.`,
  stillReading: 'The images are still being read. Send again in a moment.',
  /** What went with a queued message. */
  attached: (n: number) => plural(n, { one: '1 image', other: `${number(n)} images` }),
  image: (n: number) => `Image ${n}`,
  size: (width: number, height: number) => `${width} × ${height}`,
}

/** A thread's items as a window holds them (shared/items/items.ts). */
const items = {
  /** The files that went with a queued message. */
  attachedFiles: (n: number) => plural(n, { one: '1 file', other: `${number(n)} files` }),
  /** All that went with it: "1 image, 2 files". */
  attached: (parts: ReadonlyArray<string>) => list(parts, 'unit'),
}

/** Changes to what an issue is filed with (shared/cards/DraftCard.tsx). */
const draftCard = {
  /** What else an issue is filed with: Project: Q4 launch. */
  detail: (name: string, value: string) => `${name}: ${value}`,
  values: (values: ReadonlyArray<string>) => list(values, 'unit'),
  none: 'none',
  names: {
    labels: 'Labels',
    assignees: 'Assignees',
    status: 'Status',
    assignee: 'Assignee',
    project: 'Project',
    milestone: 'Milestone',
    cycle: 'Cycle',
    parent: 'Part of',
    estimate: 'Estimate',
    type: 'Type',
    components: 'Components',
    due: 'Due',
  },
  priorities: {
    urgent: 'Urgent',
    high: 'High',
    medium: 'Medium',
    low: 'Low',
  },
}

/** What keeps a place a task waits for (shared/cards/Holders.tsx). */
const holders = {
  /** The pill, naming the servers that keep a place. */
  holding: 'Keeping a place',
  front: 'Move to the front of the line',
}

/** A repository on this computer, put on a code host (shared/cards/PutOnHost.tsx). */
const putOnHost = {
  title: (host: string, thing: string) => `A new ${thing} on ${host}`,
  create: 'Create and push',
  back: 'Back',
  note: (branch: string) => `Makes it empty, then pushes ${branch}. Tasks open their changes there from then.`,
  /** What a host calls a repository. */
  things: { project: 'project', repository: 'repository' },
}

/** A run of the project, in its thread (shared/cards/RunOf.tsx). */
const runOf = {
  notKept: 'Output not kept.',
}

/** A permission's command, said short (shared/calls/callCommand.ts). */
const callCommand = {
  script: 'Run a script',
  commands: 'Run commands',
}

/** What waits on the person (shared/calls/calls.ts). */
const calls = {
  /** Where an answer was given at the command line, said in place of the computer's name. */
  commandLine: 'the command line',
  /** Where a question the coordinator asks waits. */
  coordinator: 'Coordinator',
  /** What the window says where Done or Keep for later was answered and the task didn't move, by why it didn't. */
  unmoved: {
    pullOpen: 'Its pull request is open, so it waits there: merge or close it first.',
    waits: 'Something of it waits on you, so it stays as it was.',
    other: 'Althar couldn’t move it, so it stays as it was.',
  },
}

/** A permission call (shared/calls/permissions.ts). */
const permissions = {
  /** A rule that let a request through, as its receipt says it. */
  prefix: (pattern: string) => `commands starting “${pattern}”`,
  exact: 'this exact command',
  /** How long a call has waited. */
  minutes: (minutes: number) => `${minutes} min`,
  hours: (hours: number) => `${number(hours)} h`,
  hoursMinutes: (hours: number, minutes: number) => `${number(hours)} h ${minutes} min`,
  /** A call that waits while the person is away: how long, and where else it reached them. */
  waiting: (waited: string, device: string, at: string) => `Waiting ${waited} · sent to your ${device} at ${at}`,
}

/** An agent's question (shared/calls/questions.ts). */
const questions = {
  /** Why a question no longer waits. */
  withdrawn: {
    turn: 'The agent went on without an answer.',
    task: 'The task stopped.',
  },
  answer: 'Answer',
  /** Under a question in a list, where the agent said nothing first: who asks, and where. */
  asks: (model: string, where: string | null) => (where === null ? `${model} asks, as the coordinator` : `${model} asks, in ${where}`),
  /** Under a question in a list: the others asked with it. */
  more: (n: number) => plural(n, { one: 'and 1 more question', other: `and ${number(n)} more questions` }),
}

export const thread = {
  thread: blocksOf,
  threadBlocks,
  systemLines,
  rounds,
  turnTime,
  commandOutput,
  earlierTurns,
  ruleReceipt,
  settingChangeOf,
  signed,
  threadHost,
  wayOut,
  files,
  handed,
  images,
  items,
  draftCard,
  holders,
  putOnHost,
  runOf,
  callCommand,
  calls,
  permissions,
  questions,
}
