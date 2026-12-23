/** What ⌘K finds: the rows made of the workspace's projects and documents. */
const finderEntries = {
  /** Where a found thing stands, by its state. */
  stands: {
    running: 'Running',
    waiting: 'Needs you',
    ready: 'Ready',
    planned: 'Planned',
    held: 'Held',
    stopped: 'Stopped',
    kept: 'Kept for later',
    done: 'Done',
    abandoned: 'Abandoned',
    open: 'Open',
    draft: 'Draft',
    merged: 'Merged',
    closed: 'Closed',
  },
  openHere: 'Open the thread here',
  open: 'Open',
  openOnHost: 'Open on its host',
  copy: 'Copy',
  stop: 'Stop task',
  resume: 'Resume task',
  allow: (what: string) => `Allow ${what}`,
  merge: (change: string) => `Merge ${change}`,
  home: 'Home',
  /** Words a settings section is also found by, not shown. */
  settingsKeywords: 'settings preferences',
  settings: 'Settings',
  newProject: 'New project',
  planUsage: 'Plan usage',
  dictate: 'Dictate',
  /** Words dictation is also found by, not shown. */
  dictateKeywords: 'voice speak microphone talk',
  board: 'Board',
  conversation: 'Conversation',
  artifacts: 'Artifacts',
  automations: 'Automations',
  projectSettings: 'Project settings',
  ask: 'Ask the coordinator',
  openInEditor: 'Open in editor',
  copyPath: 'Copy path',
}

const finderView = {
  /** A row's only action while placing something: it goes there. */
  placeHere: 'Place it here',
  noProject: 'Open a project to ask its coordinator.',
  notOpened: 'The file could not be opened. Check your editor in Settings.',
  notRefreshed: 'Search could not refresh.',
  filesUnread: 'File names could not be read.',
  tryAgain: 'Try again',
  reading: 'Reading your projects…',
  indexing: 'Indexing conversation history…',
}

/** The one box of ⌘K. */
const oneBox = {
  /** What a prefix narrows the search to: its chip, and the field's words then. */
  scopes: {
    numbers: { name: 'Pull requests and issues', search: 'Search pull requests and issues…' },
    files: { name: 'Files', search: 'Search files…' },
    said: { name: 'What was said', search: 'Search what was said…' },
    notes: { name: 'Notes', search: 'Search notes…' },
    actions: { name: 'Actions', search: 'Search actions…' },
  },
  ask: 'Ask the coordinator',
  /** The row that asks the coordinator what was typed, given quoted. */
  askRow: <T>(quoted: T) => ['Ask the coordinator', ' ', quoted],
  /** The row that starts a task of what was typed, given quoted. */
  startRow: <T>(quoted: T) => ['Start a task ', quoted],
  quoted: (text: string) => `“${text}”`,
  /** What is put in the coordinator's composer, as the person's own message. */
  startMessage: (text: string) => `Start a task: ${text}`,
  relatedPassages: 'Related passages',
  projects: 'Projects',
  recent: 'Recent',
  thisTask: 'This task',
  needsYou: 'Needs you',
  actions: 'Actions',
  searchOnly: 'Search only',
  useTheWords: 'Use the words',
  topHit: 'Top hit',
  searchActions: 'Search actions…',
  askAbout: 'Ask about any task, decision or change…',
  placeIt: 'Place it in a project or a task…',
  searchOrDo: 'Search or do anything…',
  label: 'Search',
  results: 'Results',
  notStarted: 'Search could not start.',
  tryAgain: 'Try again',
  writeQuestion: 'Write a question for the coordinator. Enter opens its composer for you to send.',
  /** The key that turns what is typed into a question. */
  tabKey: 'Tab',
  open: 'Open',
}

/** A row of what was found. */
const finderParts = {
  /** The key that picks the chosen row, where it has no symbol. */
  enterKey: 'Enter',
  /** Who said a line that was found. */
  who: { you: 'You', lead: 'Lead', coordinator: 'Coordinator' },
}

/** The headings the finds of each kind are under. */
const finderKinds = {
  task: 'Tasks',
  pull: 'Pull requests',
  issue: 'Issues',
  conversation: 'Conversations',
  said: 'What was said',
  note: 'Notes',
  file: 'Files',
  place: 'Places',
  action: 'Actions',
}

const searchNotice = {
  tryAgain: 'Try again',
  dismiss: 'Dismiss',
}

export const finder = { finderEntries, finderView, oneBox, finderParts, finderKinds, searchNotice }
