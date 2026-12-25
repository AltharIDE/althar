/* Settings itself and what is Althar's own in it: About Althar, its version, its panel and where it keeps its data. */

/** The head of About Althar. */
interface AboutHeaderText {
  /** The label over the name, which says what stage Althar is at. */
  stage: string
  name: (version: string) => string
  website: string
  notes: string
  community: string
  /** Opens the licences of what Althar is made with. */
  licences: string
  report: string
  check: string
  checking: string
}

const aboutHeader: AboutHeaderText = {
  stage: 'Early access',
  name: (version) => `Althar ${version}`,
  website: 'Website',
  notes: 'What’s new',
  community: 'Discord',
  licences: 'Licences',
  report: 'Report a problem',
  check: 'Check for updates',
  checking: 'Checking…',
}

/** About Althar: whether it sends usage data and crash reports. */
interface HelpImproveText {
  title: string
  /** What both send and never send. */
  note: string
  usage: string
  crashes: string
  /** Why both are off, whatever was chosen. */
  doNotTrack: string
}

const helpImprove: HelpImproveText = {
  title: 'Help improve Althar',
  note: 'Anonymous. Never your code or any name.',
  usage: 'Usage data',
  crashes: 'Crash reports',
  doNotTrack: 'Off while DO_NOT_TRACK is set.',
}

/** Which Althar this is, at the foot of Settings. */
interface AppVersionText {
  name: (version: string) => string
  notes: string
}

const appVersion: AppVersionText = { name: (version) => `Althar ${version}`, notes: 'What’s new' }

/** Settings as a panel from the window's bar: its name. */
interface ControlCenterText {
  label: string
}

const controlCenter: ControlCenterText = { label: 'Settings' }

interface ControlLineText {
  yours: string
}

const controlLine: ControlLineText = { yours: 'needs you' }

interface ControlDetailText {
  back: string
}

const controlDetail: ControlDetailText = { back: 'Back to all settings' }

interface ControlLinkText {
  off: string
}

const controlLink: ControlLinkText = { off: 'Off' }

/** About › Storage: where Althar keeps its data, and how big each place is. */
interface StorageText {
  title: string
  measuring: string
  /** The size, in bytes, as words: 2.3 GB. */
  size: (bytes: number) => string
  /** The walk ran out of time, so the size is a lower bound: at least this much. */
  approximate: (size: string) => string
  /** Some entries couldn't be read and are left out of the size. */
  unreadable: (count: number) => string
  /** Opening the place failed, with what the system said. */
  couldntOpen: (why: string) => string
  missing: string
  failed: string
  /** Opens the place in the system's file manager: Show in Finder. */
  show: string
  /** Names a Show button for a screen reader: what it does, then the place. */
  showLabel: (show: string, place: string) => string
  /** A tile's share of all the places: 81%, or under 1%. */
  share: (fraction: number) => string
  /** Names a Copy path button: what it does, then the place. */
  copyPath: (place: string) => string
  /** Names the path, to select, where the clipboard refused it. */
  pathOf: (place: string) => string
  /** Where the place that can be freed is freed. */
  freeUp: string
  measureAgain: string
}

const unit = (bytes: number, power: number) => {
  const value = bytes / 1024 ** power
  return value < 10 ? value.toFixed(1) : String(Math.round(value))
}

const storage: StorageText = {
  title: 'Storage',
  measuring: 'measuring…',
  // 12 KB, 640 MB, 2.3 GB.
  size: (bytes) => {
    if (bytes < 1024) return `${bytes} B`
    if (bytes < 1024 ** 2) return `${Math.round(bytes / 1024)} KB`
    if (bytes < 1024 ** 3) return `${unit(bytes, 2)} MB`
    if (bytes < 1024 ** 4) return `${unit(bytes, 3)} GB`
    return `${unit(bytes, 4)} TB`
  },
  approximate: (size) => `at least ${size}`,
  couldntOpen: (why) => `Couldn’t open it: ${why}`,
  unreadable: (count) => (count === 1 ? '1 item couldn’t be read' : `${count} items couldn’t be read`),
  missing: 'not there yet',
  failed: 'couldn’t be measured',
  show: 'Show in Files',
  showLabel: (show, place) => `${show}, ${place}`,
  share: (fraction) => (fraction < 0.01 ? '<1%' : `${Math.round(fraction * 100)}%`),
  copyPath: (place) => `Copy path, ${place}`,
  pathOf: (place) => `Path, ${place}`,
  freeUp: 'Free up space',
  measureAgain: 'Measure again',
}

export const altharWords = { aboutHeader, helpImprove, appVersion, controlCenter, controlLine, controlDetail, controlLink, storage }
