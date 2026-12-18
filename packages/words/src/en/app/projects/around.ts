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
  gone: 'The page stopped.',
  reload: 'Reload',
  /** A run on a worker the page shows, once it ended or was stopped: where it answered no longer does. */
  runStopped: (shown: string | null) => (shown === null ? 'This run has stopped.' : `This run has stopped, so ${shown} doesn’t answer.`),
  runAgain: 'Run again',
  /** Who is acting on the page now, and that the person's own press in it ends that. */
  atWorkTask: 'The lead is at work on this page. A click or key press from you stops the lead.',
  atWorkProject: 'The coordinator is at work on this page. A click or key press from you stops the coordinator.',
}

const pageTab = {
  comments: 'Comments for the conversation',
}

export const around = { foot, pageView, pageTab }
