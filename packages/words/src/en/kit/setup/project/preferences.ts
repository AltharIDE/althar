/* The app's own preferences and the frame settings are drawn in (Preferences, SettingsLayout, SettingsNav, SettingParts). */

/** A group of settings on a settings page. */
const settingGroup = {
  /** The ⓘ beside a group's name, by the name. */
  about: (title: string) => `About ${title.toLowerCase()}`,
}

/** One setting on a settings page. */
const settingRow = {
  /** The ⓘ beside a setting's name, by the name. */
  moreAbout: (title: string) => `More about ${title.toLowerCase()}`,
}

/** SettingInfo: the ⓘ beside a name, where nothing names it. */
const settingInfo: { label: string } = { label: 'More about this' }

/** SettingsLayout: a page of settings. */
const settingsLayout = {
  /** The ⓘ beside a page's title, by the title. */
  about: (title: string) => `About ${title}`,
}

/** SettingsNav: the sections down the side. */
interface SettingsNavText {
  /** Said after a section's name where something in it waits on the person. */
  yours: string
}

const settingsNav: SettingsNavText = { yours: 'needs you' }

/** KeepAwake: whether Althar keeps the computer from sleeping while work runs. */
interface KeepAwakeText {
  title: string
  note: string
  battery: string
  /** On a settings page, on battery as a row of its own beside it: named whole, with what it costs. */
  batteryRow: string
  batteryNote: string
  /** In the note's place, where the system wouldn't let Althar hold it awake: the setting is on, and does nothing here. */
  refused: string
}

/** `thisDevice` is this Mac, this PC. */
const keepAwake = (thisDevice: string): KeepAwakeText => ({
  title: `Keep ${thisDevice} awake while work runs`,
  note: 'The display can still sleep.',
  battery: 'On battery too',
  batteryRow: 'Stay awake on battery',
  batteryNote: 'Drains the battery faster.',
  refused: `Can’t keep ${thisDevice} awake here.`,
})

/** The machine the default comes from: how many it runs at once by default, its memory in GB and its cores. */
interface Machine {
  readonly count: number
  readonly memory: number
  readonly cores: number
}

/** AgentsAtOnce: how many tasks' agents work at once. */
interface AgentsAtOnceText {
  title: string
  /** What the number means as it moves: at the default, what it comes from; past it, what that does to this Mac. */
  note: (count: number, machine: Machine) => string
  /** Compact, one plain line whatever the number. */
  short: string
  /** The default's mark on the scale. */
  mark: (machine: Machine) => string
  /** The number as a screen reader says it: the default's, said to be. */
  value: (count: number, machine: Machine) => string
  /** Goes back to the default. */
  reset: string
}

/** `thisDevice` is this Mac, this PC. */
const agentsAtOnce = (thisDevice: string): AgentsAtOnceText => ({
  title: 'Agents at once',
  note: (n, { count, memory, cores }) => {
    if (n === count) return `Default for ${memory} GB and ${cores} cores`
    if (n <= count) return 'Below the default'
    if (n <= count + 2) return 'Tests may slow down'
    return 'May run hot'
  },
  short: 'The rest wait their turn',
  mark: ({ count }) => `${count} · ${thisDevice}`,
  value: (n, { count }) => (n === count ? `${n}, ${thisDevice}’s default` : String(n)),
  reset: 'Use the default',
})

/** OpenFilesIn: which editor a task's files open in. */
interface OpenFilesInText {
  title: string
  /** What the choice is for, under the section's ⓘ. */
  note: string
  /** With no editor found: what will be here, and how one gets here. */
  none: string
  noneLine: string
  /** Looks for editors again, once one is installed. */
  lookAgain: string
}

/** `fileManager` is Finder, File Explorer, Files. */
const openFilesIn = (fileManager: string): OpenFilesInText => ({
  title: 'Open files in',
  note: 'A task’s files and its folder open in this editor, from its changes, its conversation and its menu.',
  none: 'No editor found',
  noneLine: `Install an editor such as VS Code, Cursor or Zed, and it shows here. Until then, files open in ${fileManager}.`,
  lookAgain: 'Look again',
})

/** DictationSettings: the microphone dictation hears, and its speech model. */
interface DictationSettingsText {
  microphone: string
  microphoneNote: string
  systemDefault: string
  permission: string
  allowed: string
  denied: string
  /** Where the system asks the first time (macOS). */
  ask: string
  openSettings: string
  /** The word at the row's end, for each. */
  states: Record<'allowed' | 'denied' | 'ask', string>
  model: string
  remove: string
  /** Under Remove, once the model is here. */
  removeNote: string
  /** What the model's line says, with `removeNote` after it. */
  withRemoveNote: (note: string, removeNote: string) => string
  /** Where the model isn't on the computer: what dictating does. */
  absent: (name: string, size: string) => string
  present: (name: string, onDisk: string) => string
  /** A download that stopped part-way left some of it on disk. */
  partial: (name: string, onDisk: string, size: string) => string
  downloading: (name: string, got: string, size: string) => string
}

const dictationSettings: DictationSettingsText = {
  microphone: 'Microphone',
  microphoneNote: 'Which input dictation listens to.',
  systemDefault: 'System default',
  permission: 'Permission',
  allowed: 'Dictation is allowed to use the microphone.',
  denied: 'The microphone is turned off for Althar, so dictation can’t hear you.',
  ask: 'The system asks the first time you dictate.',
  // oxlint-disable-next-line althar/mac-only -- shown only where Althar can open the settings: not on Linux, and Windows says its own
  openSettings: 'Open System Settings',
  states: { allowed: 'Allowed', denied: 'Not allowed', ask: 'Not asked yet' },
  model: 'Speech model',
  remove: 'Remove',
  removeNote: 'Removing it frees the space. The next time you dictate, Althar downloads it again.',
  withRemoveNote: (note, removeNote) => `${note} ${removeNote}`,
  absent: (name, size) => `${name} isn’t on this computer. Dictating downloads it first (${size}).`,
  present: (name, onDisk) => `${name}, ${onDisk} on disk.`,
  partial: (name, onDisk, size) => `${name} is only partly here: ${onDisk} of ${size} on disk.`,
  downloading: (name, got, size) => `Downloading ${name}: ${got} of ${size}.`,
}

/** NotificationSettings: what comes as a notification. */
interface NotificationSettingsText {
  calls: string
  callsNote: string
  ready: string
  stopped: string
  badge: string
}

const notificationSettings: NotificationSettingsText = {
  calls: 'A call waits on you',
  callsNote: 'A permission, a plan to look at, a question.',
  ready: 'A task is ready for you',
  stopped: 'Work stopped and couldn’t start again',
  // oxlint-disable-next-line althar/mac-only -- the app says the system's own count (features/settings/setting/text.ts)
  badge: 'Count them on the Dock icon',
}

/** NotificationPermission: whether the system shows Althar's notifications, as far as it has said, and a test. The Mac's words. */
interface NotificationPermissionText {
  title: string
  /** The system showed the last one: on a Mac, that means they're on. */
  allowed: string
  /** The system turned the last one away. */
  denied: string
  /** The system hasn't said: it says only as a notification is sent. */
  unknown: string
  openSettings: string
  /** The word at the row's end, where the system has said. */
  states: Record<'allowed' | 'denied', string>
  /** Sends a notification now, as Althar's would. */
  test: string
  /** The same, once one was sent from here. */
  again: string
}

const notificationPermission: NotificationPermissionText = {
  title: 'Permission',
  allowed: 'Notifications are on for Althar.',
  denied: 'Notifications are off for Althar, so none reach you.',
  // oxlint-disable-next-line althar/mac-only -- Windows says its own (words.app's notifyWindows); Linux has no such row
  unknown: 'macOS doesn’t say whether they’re on until Althar sends one.',
  // oxlint-disable-next-line althar/mac-only -- Windows says its own (words.app's notifyWindows); Linux has no such row
  openSettings: 'Open System Settings',
  states: { allowed: 'Allowed', denied: 'Not allowed' },
  test: 'Send a test',
  again: 'Send another',
}

/** NotificationSound: which sound a notification plays. */
interface NotificationSoundText {
  title: string
  note?: string
  none: string
  /** The system's own sound, where there are no named ones to choose from. */
  system: string
  play: (sound: string) => string
}

const notificationSound: NotificationSoundText = {
  title: 'Sound',
  none: 'None',
  system: 'The system’s sound',
  play: (sound) => `Play ${sound}`,
}

/** UsageData: whether Althar sends anonymous usage data. */
interface UsageDataText {
  title: string
  note: string
  /** Why it is off, whatever was chosen. */
  doNotTrack: string
}

const usageData: UsageDataText = {
  title: 'Usage data',
  note: 'Anonymous. Never your code or any name.',
  doNotTrack: 'Off while DO_NOT_TRACK is set.',
}

/** CrashReports: whether Althar sends crash reports, as a row of settings. */
interface CrashReportsText {
  title: string
  note: string
  /** Why it is off, whatever was chosen. */
  doNotTrack: string
}

const crashReports: CrashReportsText = {
  title: 'Crash reports',
  note: 'What failed, and where. Never your code or any name.',
  doNotTrack: 'Off while DO_NOT_TRACK is set.',
}

/** CrashReportsLine: the same, as one line on a first screen: each of `note` and `doNotTrack` follows `title`. */
interface CrashReportsLineText {
  title: string
  note: string
  doNotTrack: string
}

const crashReportsLine: CrashReportsLineText = {
  title: 'Crash reports',
  note: 'go to Althar’s team. Never your code or any name.',
  doNotTrack: 'are off while DO_NOT_TRACK is set.',
}

/** EdgeScene: the menu bar of another app, in the picture of where Althar shows. */
const edgeScene = {
  menus: 'File Edit View',
}

/** BrowserPreferences: the pages beside conversations. */
interface BrowserPreferencesText {
  links: string
  linksNote: string
  linksNoteBeside: string
  linksNoteOutside: string
  local: string
  beside: string
  outside: string
  keep: string
  keepNote: string
  keeps: Readonly<Record<'page' | 'quit' | 'task' | 'site', string>>
  stored: string
  storedNote: string
  cleared: string
  clear: string
}

const browserPreferences: BrowserPreferencesText = {
  links: 'Links from threads',
  linksNote:
    'What runs on this computer opens beside; the web, where you’re signed in, opens in your browser. A task’s run always opens beside.',
  linksNoteBeside: 'Every link opens beside the conversation, the web too. A task’s run always opens beside.',
  linksNoteOutside: 'Every link opens in your browser. A task’s run still opens beside its conversation.',
  local: 'Local only',
  beside: 'All beside',
  outside: 'All in your browser',
  keep: 'Keep cookies',
  keepNote: 'Each task’s pages keep their own, apart from your browser’s and other tasks’.',
  keeps: {
    page: 'Until the page closes',
    quit: 'Until Althar quits',
    task: 'Until the task is done',
    site: 'As long as each site asks',
  },
  stored: 'Cookies and storage',
  storedNote: 'What every page beside a conversation has kept.',
  cleared: 'None kept.',
  clear: 'Clear all',
}

export const preferences = {
  settingGroup,
  settingRow,
  settingInfo,
  settingsLayout,
  settingsNav,
  keepAwake,
  agentsAtOnce,
  openFilesIn,
  dictationSettings,
  notificationSettings,
  notificationPermission,
  notificationSound,
  usageData,
  crashReports,
  crashReportsLine,
  edgeScene,
  browserPreferences,
}
