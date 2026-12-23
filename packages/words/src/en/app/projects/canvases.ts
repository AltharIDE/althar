/** An artifact as its project's board shows it. */
const artifactOnBoard = {
  drawing: 'Drawing',
  drawingNext: (version: number) => `Drawing v${version}`,
  asks: 'Asks you',
  /** What a permission that can't be undone says after its action. */
  cantUndo: 'Can’t be undone',
  /** A permission to do what can't be undone: what it does, then that it can't. */
  irreversible: (verb: string) => `${verb}. Can’t be undone.`,
  /** A permission to run a command, whose command is long or is all it said: the board never prints it. */
  wantsToRun: 'Wants to run a command',
  /** Any other ask whose own words are long. */
  wantsAllowed: 'Wants to be allowed something',
  failed: (why: string) => `Your answer didn’t go: ${why}`,
}

/** An artifact in its room, with its chat beside it. */
const artifactRoom = {
  placeholder: 'Ask about it, or say what to change',
  chat: 'Its chat',
  startFailed: (why: string) => `Couldn’t start its chat. ${why}`,
  sendFailed: (why: string) => `Couldn’t send it. ${why}`,
  again: 'Try again',
  drawing: 'First version',
  undrawn: 'Not drawn yet',
  width: 'Width of its chat',
  lead: 'Lead',
  /** Who made a canvas's latest version. */
  byCoordinator: 'Coordinator',
  byLead: (task: string) => `Lead of ${task}`,
  /** Where the task that lead has goes by no name. */
  aTask: 'a task',
  /** The key that goes back, as its cap says it. */
  backKey: 'esc',
}

/** What a format is called in the menu, and what it saves as. */
const format = (name: string, hint: string): readonly [string, string] => [name, hint]

const downloadCanvas = {
  label: 'Download',
  busy: 'Downloading…',
  failed: 'Couldn’t download it',
  again: 'Try again',
  formats: {
    source: {
      markdown: format('Markdown', '.md'),
      mermaid: format('The diagram’s words', '.mmd'),
      svg: format('SVG', '.svg'),
      picture: format('The picture', ''),
      html: format('Its source', ''),
      boards: format('Its source', ''),
    },
    files: format('Its files', 'a folder'),
    png: format('PNG', '.png'),
    pdf: format('PDF', '.pdf'),
    svg: format('SVG', '.svg'),
  },
  boards: { png: format('PNG, a board each', 'a folder'), pdf: format('PDF, a page a board', '.pdf') },
}

const saveCanvas = {
  save: 'Save to repo',
  saving: 'Saving…',
  inGit: 'In git',
  failed: 'Saving failed',
  label: 'Save to repo',
  pr: 'A pull request of its own',
  main: 'Straight to its default branch',
  follow: 'a commit each version',
  once: 'committed when you save',
  /** The project's rule for its artifacts, in a few words: where they go, and when. */
  rule: (where: string, when: string) => `${where}, ${when}`,
}

export const canvases = { artifactOnBoard, artifactRoom, downloadCanvas, saveCanvas }
