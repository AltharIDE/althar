/* What the person says and picks in a conversation (shared/conversation, composer, models, dictation, code, instructions). */

import { formats } from '../../../formats'

const { list, number, plural } = formats('en-GB')

/** 1 → Next, 2 → 2nd, 3 → 3rd, 11 → 11th. */
const ordinal = (n: number) => {
  if (n === 1) return 'Next'
  const tens = n % 100
  const suffix = tens >= 11 && tens <= 13 ? 'th' : n % 10 === 1 ? 'st' : n % 10 === 2 ? 'nd' : n % 10 === 3 ? 'rd' : 'th'
  return `${n}${suffix}`
}

/** How busy this computer's agents are, as work that waits for one says it: a count, never the tasks. */
const busyAgents = (busy: number, atOnce: number) =>
  busy > atOnce
    ? `${number(busy)} agents busy, ${number(atOnce)} at a time`
    : `${number(busy)} ${plural(busy, { one: 'agent', other: 'agents' })} busy`

export const input = {
  agents: {
    /** A quiet wait on something outside: why, when it was last checked (null: not yet), when next, and what failed. */
    externalWait: (reason: string, lastChecked: string | null, nextCheck: string, error: string | null) =>
      `Waiting: ${reason}. ${lastChecked === null ? 'Not checked yet' : `Last checked ${lastChecked}`}; next check ${nextCheck}.${error === null ? '' : ` ${error}`}`,
    /** A step held before its agent ran out: what waits (`alone` where only the agent is said), for whom, and until when. */
    waitsFor: {
      alone: (agent: string, at: string) => `Waiting for ${agent} until ${at}`,
      review: (agent: string, at: string) => `The review waits for ${agent} until ${at}`,
      settle: (agent: string, at: string) => `The fixes wait for ${agent} until ${at}`,
      work: (agent: string, at: string) => `The work waits for ${agent} until ${at}`,
    },
    /** The same, once the agent has run out of usage. */
    outOfUsage: {
      alone: (agent: string, at: string) => `${agent} is out of usage until ${at}`,
      review: (agent: string, at: string) => `The review waits: ${agent} is out of usage until ${at}`,
      settle: (agent: string, at: string) => `The fixes wait: ${agent} is out of usage until ${at}`,
      work: (agent: string, at: string) => `The work waits: ${agent} is out of usage until ${at}`,
    },
    /** The same, where nothing said when its usage resets: when it is tried again. */
    outNoReset: {
      alone: (agent: string, at: string) => `${agent} is out of usage: trying again at ${at}`,
      review: (agent: string, at: string) => `The review waits: ${agent} is out of usage, trying again at ${at}`,
      settle: (agent: string, at: string) => `The fixes wait: ${agent} is out of usage, trying again at ${at}`,
      work: (agent: string, at: string) => `The work waits: ${agent} is out of usage, trying again at ${at}`,
    },
    /** What stops the agent on this computer, as the runtime says it. */
    cantStart: (why: string) => `Can't start: ${why}`,
    waitingForConnection: 'Waiting for the connection',
    tryingAgain: (service: string, at: string) => `${service} failed: trying again at ${at}`,
    /** Work waiting for a free agent on this computer: how many are busy, and how many run at a time. */
    queued: (busy: number, atOnce: number) => `Waiting · ${busyAgents(busy, atOnce)}`,
    busy: busyAgents,
    /** Work placed on a worker waits for it. */
    waitsForWorker: (worker: string) => `Waits for ${worker}`,
    waitsForBusyWorker: (worker: string, busy: number, atOnce: number) =>
      `Waits for ${worker} · ${number(busy)} of ${number(atOnce)} at work`,
    /** Why a task is held back, on hover. `where` is this computer (This Mac); `until` is what frees it up. */
    heldWhy: (where: string, atOnce: number, configured: number | undefined, until: string) =>
      `${where} lets ${number(atOnce)} ${plural(atOnce, { one: 'agent', other: 'agents' })} work at a time${configured === undefined ? '' : `, of your ${number(configured)}`}, ${until}.`,
    atOnce: (atOnce: number) => `${number(atOnce)} at a time`,
    atOnceOf: (atOnce: number, configured: number) => `${number(atOnce)} of ${number(configured)} at a time`,
    /** Where a task stands in its project's line. */
    inLine: (place: number) => `${ordinal(place)} in line`,
    /** The same, on the chip over its composer; Up next is the board's line. */
    upNext: (place: number) => `${place === 1 ? 'First' : ordinal(place)} in Up next`,
    /** A task holding an agent only by what it left running, by name (one or two), else how many commands. */
    leftRunning: (title: string, names: ReadonlyArray<string>) =>
      `${title}: ${names.length === 0 ? 'what it' : names.length <= 2 ? list(names) : `${number(names.length)} commands`} left running`,
    /** A task holding more than one agent. */
    holding: (title: string, count: number) => `${title} (${number(count)})`,
    queuedCount: (n: number) => (n === 1 ? 'Waiting' : `${number(n)} waiting`),
    /** How many of a project's tasks wait, and for what, under its name on the home. */
    queuedOf: {
      forWorker: (n: number, worker: string) => `${n === 1 ? 'Waiting' : `${number(n)} waiting`} · for ${worker}`,
      heldBack: (n: number, until: string) => `${n === 1 ? 'Waiting' : `${number(n)} waiting`} · held back ${until}`,
      busy: (n: number, busy: number, atOnce: number) => `${n === 1 ? 'Waiting' : `${number(n)} waiting`} · ${busyAgents(busy, atOnce)}`,
    },
    /** What an agent signs in to, where it isn't a product's plan. */
    signInAccount: 'your account',
    signInPage: 'the sign-in page',
    /** Said before the person signs in to Antigravity (ADR-050). */
    antigravityCaution: 'Google’s terms may count signing in to Antigravity from another app as a breach, which can suspend the account.',
  },

  models: {
    /** Effort levels the agents write as one word, by that word. */
    efforts: { xhigh: 'Extra high' } as Readonly<Record<string, string>>,
    /** Whether an agent is signed in, by its sign-in state; `here` is this computer (this Mac). */
    how: (here: string) => ({ signed_in: 'signed in', unknown: here, signed_out: 'signed out' }),
    /** How a model is reached, on hover. */
    via: (agent: string) => `via ${agent}`,
    viaAccount: (agent: string, account: string) => `via ${agent} · ${account}`,
    /** The account added to how a model is reached, already said as `via …`. */
    withAccount: (via: string, account: string) => `${via} · ${account}`,
  },

  modelChoice: {
    notKept: (model: string, effort: string) => `Couldn’t set ${model}’s default effort to ${effort}.`,
    notSwitched: (model: string, off: boolean) => (off ? `Couldn’t switch ${model} off.` : `Couldn’t switch ${model} on again.`),
    /** The full picker's columns. */
    columns: { model: 'Model', runtime: 'Agent', context: 'Context', effort: 'Default effort' },
  },

  usePicks: {
    skills: 'Skills',
    commands: (agent: string) => `${agent}’s commands`,
    notStarted: (agent: string) => `${agent} hasn’t started yet. These are the skills in your folders.`,
  },

  composerCommands: {
    goal: {
      does: 'Keep the lead working toward an objective',
      takes: (set: boolean) => (set ? 'a new objective' : 'what the lead should keep working toward'),
      title: 'Goal',
      notSet: 'Not set',
      what: (turns: number) => `The lead keeps working toward it on its own, up to ${turns} turns, until it’s done or stuck.`,
      status: {
        active: 'Active',
        paused: 'Paused',
        blocked: 'Blocked',
        complete: 'Complete',
        limited: 'Limit reached',
        waiting: 'Waiting',
      },
      turns: (status: string, rounds: number, limit: number) => `${status} · ${rounds} of ${limit} turns`,
      pause: 'Stop working toward it for now',
      resume: 'Go on working toward it',
      edit: 'Change the objective',
      clear: 'Remove the goal',
      set: 'Set the goal',
      replace: 'Replace the goal',
      save: 'Save the goal',
      task: 'Start a task that keeps working toward an objective',
      newTask: 'A new task',
      taskWhat: (turns: number) =>
        `The coordinator plans a task toward it, and its lead keeps working toward it on its own, up to ${turns} turns.`,
      start: 'Start a task toward it',
    },
    model: { does: (owner: string) => `Change the ${owner}’s model`, takes: 'a model', current: 'Current' },
    compact: { does: 'Compact the conversation', full: (percent: number) => `${percent}% full` },
    interrupt: { does: (owner: string) => `Interrupt the ${owner}` },
    rename: { does: 'Rename the task', takes: 'a new title' },
    run: { does: 'Run the project', takes: 'what to run', own: (repository: string) => `${repository}’s own way to run` },
    ship: {
      does: (reviewed: boolean) => (reviewed ? 'Review it and send it up' : 'Send it up'),
      commits: (n: number) => plural(n, { one: '1 commit', other: `${number(n)} commits` }),
    },
    done: { does: 'Mark it done' },
    keep: { does: 'Keep it for later' },
    change: { does: 'Make it a change, with a review and a pull request' },
    board: { does: 'Move it to the board' },
    scratch: { does: 'Move it to Scratch' },
    aside: { does: 'Ask on the side', takes: 'what to ask', start: 'Start the aside' },
    clear: { does: 'Clear the conversation' },
  },

  /** "Help me fix it" on a failed run: the prompt put in the composer, which the person sends as their own message. */
  helpMeFix: {
    /**
     * `name` is the run's, null where it is only its command; `code` its exit code, where known; `tail` the end of its
     * output, null where none is kept, and then `last`, the last line it printed, where known.
     */
    prompt: (run: {
      readonly name: string | null
      readonly command: string
      readonly code: number | null
      readonly tail: string | null
      readonly last: string | null
    }) => {
      const called = run.name === null ? `\`${run.command}\`` : `“${run.name}”`
      const how = run.code === null ? 'failed' : `failed with exit code ${run.code}`
      const out =
        run.tail === null
          ? `Its output is no longer kept${run.last === null ? '' : `; the last line it printed was: ${run.last}`}. Run it again to see it.`
          : `The end of its output:\n\`\`\`\n${run.tail}\n\`\`\``
      return `Help me fix it: ${called} ${how}. ${out}\nFind out why and fix it.`
    },
  },

  /** What the person asks the coordinator for, as their own message, to plan a draft with no plan. */
  planIt: {
    message: (title: string, slug: string) =>
      `Plan “${title}” (${slug}): it is a draft with no plan. Call propose_plan for it, or tell me why you can't.`,
  },

  /** Comments waiting in a composer: their chips and cards, and what the message says of them. */
  comments: {
    element: 'Element',
    text: 'Text',
    size: 'Size',
    font: 'Font',
    colour: 'Colour',
    background: 'Background',
    page: 'Page',
    selector: 'Selector',
    /** A comment on lines of the diff: its file, and which lines. */
    file: 'File',
    lines: 'On',
    /** A comment's status on its chip. */
    earlierVersion: 'On an earlier version',
    cropGone: 'Crop is gone',
    at: (address: string, size: string) => `${address} at ${size}`,
    /** What the lead reads before them. */
    heading: (count: number) => plural(count, { one: 'A comment on a page:', other: `${number(count)} comments on pages:` }),
    /** What the lead reads before them, where some are on canvases. */
    headingCanvas: (count: number) => plural(count, { one: 'A comment on a canvas:', other: `${number(count)} comments:` }),
    canvas: 'Canvas',
    passage: 'On',
    wholeCanvas: 'Whole canvas',
    area: 'An area of it',
    canvasLine: (name: string, version: number, place: string) => `On canvas ${name} v${version}: ${place}`,
    canvasVersion: (name: string, version: number) => `${name} v${version}`,
    board: 'Board',
    onBoard: (label: string, board: string) => `${label} on ${board}`,
    boardLine: (board: string, page: string | undefined, size: string) =>
      `Board: ${board}${page === undefined ? '' : ` on the page ${page}`}, ${size}`,
    boardOf: (board: string, page: string | undefined) => (page === undefined ? board : `${board} · ${page}`),
    pageLine: (address: string, size: string, device: string | null) =>
      `Page: ${address} at ${size}${device === null ? '' : ` (${device})`}`,
    pictureLine: (n: number) => `Picture ${n} of those attached.`,
    /** The device sizes a page is drawn at, by viewport. */
    devices: { desktop: 'desktop', laptop: 'laptop', tablet: 'tablet', phone: 'phone' },
  },

  /** Dictation's words where they differ from the kit's, which are the Mac's. */
  dictationText: {
    windows: {
      offer: 'Dictation needs a speech model on this PC',
      offerNote: 'Runs on this PC.',
      asking: 'Waiting for Windows to allow the microphone',
      deniedNote:
        'Turn on microphone access, and access for desktop apps, in Settings › Privacy & security › Microphone, then press the microphone again.',
      openPrivacy: 'Open Settings',
      noMicrophoneNote: 'Connect one, or choose an input in Settings › System › Sound.',
    },
    linux: {
      offer: 'Dictation needs a speech model on this computer',
      offerNote: 'Runs on this computer.',
      asking: 'Waiting for the system to allow the microphone',
      deniedNote:
        'The system refused the microphone. Allow it in your desktop’s privacy or sound settings, then press the microphone again.',
      noMicrophoneNote: 'Connect one, or choose an input in your desktop’s sound settings.',
    },
    /** This computer by its own name, in the Settings section's lines. */
    thisPc: 'this PC',
    thisMac: 'this Mac',
    absent: (name: string, here: string, size: string) => `${name} isn’t on ${here}. Dictating downloads it first (${size}).`,
    partial: (name: string, here: string, onDisk: string, size: string) =>
      `${name} is only partly on ${here}: ${onDisk} of ${size} on disk.`,
    windowsDenied:
      'Microphone access is off for Althar, so dictation can’t hear you. Turn on microphone access, and access for desktop apps.',
    openSettings: 'Open Settings',
    gigabytes: (gb: number) => `${gb.toFixed(1)} GB`,
    megabytes: (mb: number) => `${mb} MB`,
    /** How long a download has left. */
    aboutSeconds: (seconds: number) => `about ${seconds} s`,
    aboutMinutes: (minutes: number) => `about ${minutes} min`,
  },

  carried: {
    didntSend: "Didn't send.",
    /** Dictation said from anywhere, with no composer to say it to: where it goes is chosen once it is written. */
    place: 'Place it in…',
  },

  loose: {
    to: 'Not placed yet',
  },

  openIn: {
    /** The system's file manager shows a file; an editor opens it. */
    showIn: (name: string) => `Show in ${name}`,
    openIn: (name: string) => `Open in ${name}`,
    more: 'Open in another editor',
  },

  instructionsSection: {
    everywhere: {
      title: 'For every project',
      note: 'The coordinator and every task’s lead follow these from their next turn; reviewers don’t. A project’s own come after them, in its settings.',
    },
    project: {
      title: 'For this project',
      note: 'The coordinator and every task’s lead here follow these from their next turn, after your instructions for every project; reviewers don’t.',
    },
    others: {
      title: 'For every project',
      note: 'Given before those for this project.',
      edit: 'Edit in Settings',
    },
  },
}
