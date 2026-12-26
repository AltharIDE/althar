import { formats } from '../../../formats'

const { number, plural } = formats('en-GB')

/** A project's status line of runs and terminals, and its drawer. */
const foot = {
  label: 'Runs and terminals',
  drawer: 'Runs and terminals drawer',
  lower: 'Lower',
  open: (address: string) => `Open ${address}`,
  /** A run on a worker answers through the workspace, at no address of its own to name. */
  openPreview: 'Open its preview',
  terminalHere: 'Open a terminal where it ran',
  help: 'Help me fix it',
  stop: 'Stop',
  again: 'Run again',
  newTerminal: 'New terminal',
  newTerminalHere: 'New terminal here',
  /** Puts away the line saying why a run or a terminal couldn't be closed. */
  dismissProblem: 'Dismiss',
  /** The key that opens a terminal, as the window draws it. */
  terminalKey: 'Ctrl `',
  /** The key that lowers the drawer, as its cap says it. */
  lowerKey: 'Esc',
}

/** A page of the built-in browser, beside a task or a conversation, or in a tab of its own. */
const pageView = {
  label: 'Page',
  viewports: {
    fit: 'Fit the panel',
    desktop: 'Desktop',
    laptop: 'Laptop',
    tablet: 'Tablet',
    phone: 'Phone',
  },
  sized: (width: number, height: number) => `${width} × ${height}`,
  keeps: {
    page: 'until the page closes',
    quit: 'until Althar quits',
    task: 'until the task is done',
    site: 'as long as each site asks',
  },
  keepsProject: 'until the project is removed',
  taskSession: 'This task’s own session',
  projectSession: 'The project’s own session',
  taskApart: 'Cookies and storage of its own, apart from Althar, your browser and other tasks.',
  projectApart: 'Cookies and storage of its own, apart from Althar, your browser and the tasks.',
  besideTask: 'Back beside the task',
  besideProject: 'Back beside the conversation',
  empty: 'Type an address, or open a link from the conversation.',
  refused: {
    file: 'Files on this computer don’t open here.',
    scheme: 'Only web pages open here.',
    address: 'That isn’t a web address.',
  },
  signIn: (service: string) => `${service}’s sign-in opened in your browser.`,
  /** A page asked for something pages here don't get; its host is '' where it has none. */
  asked: (host: string, what: string) => `${host === '' ? 'The page' : host} asked for the ${what}, which pages here don’t get.`,
  outside: 'Open in your browser',
  download: (name: string) => `${name} wasn’t downloaded here.`,
  downloadOutside: 'Download in your browser',
  failed: (host: string) => `${host === '' ? 'The page' : host} didn’t answer.`,
  previewLoading: (n: number) =>
    plural(n, { one: 'Loading preview… 1 file received', other: `Loading preview… ${number(n)} files received` }),
  previewFailed: 'The preview couldn’t load a file it needs. Check the run’s output.',
  gone: 'The page stopped.',
  /** Why the built-in browser's engine, downloaded the first time a page opens, isn't there, or couldn't start or show the page. */
  engine: {
    unsupported: 'Althar’s built-in browser doesn’t run on this computer.',
    network: 'Althar couldn’t download its built-in browser. Check your connection.',
    checksum: 'Althar’s built-in browser arrived damaged, so it was thrown away.',
    disk: 'Althar couldn’t save its built-in browser. Check that this computer has room for it.',
    start: 'Althar’s built-in browser couldn’t start.',
    /** Where something waits for it the first time, how much of it has come, from 0 to 100; then, all of it here, how much is unpacked. */
    downloading: (percent: number) => `This needs Althar’s built-in browser, which is downloading: ${number(percent)}%`,
    unpacking: (percent: number) => `This needs Althar’s built-in browser, which is being set up: ${number(percent)}%`,
    /** The scene in the page's place while it comes, the first time only: what is happening, and under it that it happens once. */
    coming: {
      title: 'Getting Althar’s browser',
      settingUp: 'Setting up Althar’s browser',
      once: 'Only the first time',
      /** How much of it is here, in megabytes. */
      of: (got: number, total: number) => `${number(got)} of ${number(total)} MB`,
      percent: (percent: number) => `${number(percent)}%`,
      /** Nothing has come for a while: what it waits for. */
      stalled: 'Waiting for the network',
      /** What came was damaged, and it is fetched again. */
      again: 'It arrived damaged, so it’s coming again',
    },
    /** The same place where it didn't come, or didn't start: what happened, and what can be done. */
    away: {
      network: { title: 'Althar’s browser didn’t download', line: 'Check your connection. It carries on from where it stopped.' },
      checksum: { title: 'Althar’s browser arrived damaged', line: 'What came was thrown away. Try again to download it.' },
      disk: { title: 'Althar’s browser couldn’t be saved', line: 'Check that this computer has room for it.' },
      start: { title: 'Althar’s browser couldn’t start', line: 'Try again, or open the page in your browser.' },
      unsupported: { title: 'Althar’s browser doesn’t run on this computer', line: 'Pages open in your browser instead.' },
    },
  },
  tryAgain: 'Try again',
  reload: 'Reload',
  /** A run the page shows, once it ended or was stopped: where it answered no longer does. */
  runStopped: (shown: string | null) => (shown === null ? 'This run has stopped.' : `This run has stopped, so ${shown} doesn’t answer.`),
  runAgain: 'Run again',
  /** That run, asked for again from the page or a link to it: until it answers, and the page goes on to it. */
  runStarting: 'Starting the run again…',
  /** It was refused, or ended before it answered: what it printed is on its card in the conversation. */
  runNotStarted: 'The run didn’t start again.',
  /** A page of the task's on this computer that doesn't answer and Althar can't start again itself: the lead is asked to, in the person's words. */
  askLead: 'Ask the lead to start it',
  /** What that asks the lead, sent as the person's message; the page's host and port, or '' where the page says none. */
  askWords: (host: string) =>
    host === ''
      ? 'The page has stopped. Start it again and send me its link.'
      : `The page at ${host} has stopped. Start it again and send me its link.`,
  /** Who is acting on the page now, and that the person's own press in it ends that. */
  atWorkTask: 'The lead is at work on this page. A click or key press from you stops the lead.',
  atWorkProject: 'The coordinator is at work on this page. A click or key press from you stops the coordinator.',
}

const pageTab = {
  comments: 'Comments for the conversation',
}

export const around = { foot, pageView, pageTab }
