/*
 * The app's own preferences, typed: each with what it starts as and what it
 * may hold. They are kept in the profile's desktop.json (preferences.ts),
 * a key each beside the icon and the edge; a value missing or not what the
 * key holds reads as where it starts. Settings reads and changes them
 * through the main process, which is where they take effect: keeping the
 * Mac awake while work runs, which notifications show, the Dock's count and
 * a sound, whether anonymous usage data is sent, whether Althar opens at
 * login, whether the command line reaches it, and how long pages beside a
 * conversation keep their cookies. Which
 * editor files open in, where a thread's links open, and whether the bar
 * shows how hard the computer works, are the window's to use. Nothing here touches Node, so the window may read the
 * defaults and keys too.
 */

import { locales } from '@althar/words'

import { type CookieKeep, isCookieKeep } from '../browser/cookies'

interface Kind<T> {
  readonly starts: T
  readonly holds: (value: unknown) => value is T
}

const onOff = (starts: boolean): Kind<boolean> => ({ starts, holds: (value): value is boolean => typeof value === 'boolean' })

/** One of the Mac's alert sounds by its name (Glass, Ping); null for none. */
const sound: Kind<string | null> = {
  starts: null,
  holds: (value): value is string | null => value === null || (typeof value === 'string' && /^[A-Za-z][A-Za-z ]{0,39}$/.test(value)),
}

/** An editor by its id (the runtime's `ListEditors`); null for the first one found. */
const editor: Kind<string | null> = {
  starts: null,
  holds: (value): value is string | null => value === null || (typeof value === 'string' && /^[a-z0-9-]{1,40}$/.test(value)),
}

/** Light or dark, or as the system is: what Settings › Appearance offers as Light, Dark and Match the Mac, the PC or the computer. */
export type Appearance = 'light' | 'dark' | 'system'

const appearance: Kind<Appearance> = {
  starts: 'light',
  holds: (value): value is Appearance => value === 'light' || value === 'dark' || value === 'system',
}

/**
 * The language Althar's words are in: `system` follows the system's, else a locale's tag (@althar/words). `pseudo` is
 * kept too: a build with the tests' hooks offers it, and one that doesn't follows the system as for `system`
 * (preferences/language.ts).
 */
const language: Kind<string> = {
  starts: 'system',
  holds: (value): value is string => value === 'system' || value === 'pseudo' || (locales as ReadonlyArray<unknown>).includes(value),
}

/** Which accent the window's focus rings, chosen fills and selection take: Althar's violet, or the system's where it keeps them legible. */
export type AccentSource = 'althar' | 'system'

const accent: Kind<AccentSource> = {
  starts: 'althar',
  holds: (value): value is AccentSource => value === 'althar' || value === 'system',
}

/**
 * Where a link in a thread opens: beside the conversation, in the person's
 * browser, or, as it starts, beside it for a local address and in their
 * browser for the web. A task's run opens beside it in every case.
 */
export type LinksOpen = 'local' | 'beside' | 'outside'

const links: Kind<LinksOpen> = {
  starts: 'local',
  holds: (value): value is LinksOpen => value === 'local' || value === 'beside' || value === 'outside',
}

const cookies: Kind<CookieKeep> = { starts: 'task', holds: isCookieKeep }

/** A folder by its full path, on macOS and Linux or Windows; null for where the platform keeps them. */
const isFullPath = (value: unknown): value is string =>
  typeof value === 'string' && value.length < 4096 && /^(\/|[A-Za-z]:[\\/]|\\\\)/.test(value)
const folder: Kind<string | null> = { starts: null, holds: (value): value is string | null => value === null || isFullPath(value) }

/** Folders, by full path, newest first. */
const folders: Kind<ReadonlyArray<string>> = {
  starts: [],
  holds: (value): value is ReadonlyArray<string> => Array.isArray(value) && value.length <= 5 && value.every(isFullPath),
}

export const PREFERENCES = {
  /** Settings › Appearance's Language, shown once there is more than one. */
  language,
  /** Keeps the Mac from sleeping while any work runs or waits; the display may still sleep. */
  keepAwake: onOff(true),
  /** And on battery too; otherwise only while it is plugged in. */
  awakeOnBattery: onOff(false),
  /** Which editor a task's files and folder open in. */
  editor,
  /** A notification when a call waits on the person: a permission, a plan, a question. */
  notifyCalls: onOff(true),
  /** A notification when a task is ready for them. */
  notifyReady: onOff(true),
  /** A notification when work stopped and couldn't start again. */
  notifyStopped: onOff(true),
  /** How many things wait, on the Dock icon. */
  badge: onOff(true),
  /** The sound each notification plays, one of the Mac's alert sounds; none, silent. */
  sound,
  /** The sound there was before Settings' Sound card silenced them, which turning it on again puts back; none before it ever did. */
  lastSound: sound,
  /** How hard the computer works, and Althar's work's part, in the window's bar; read only while it shows. */
  showLoad: onOff(true),
  /** Anonymous usage data: the steps people take, never what they write (main/diagnostics/usageData.ts). */
  usageData: onOff(true),
  /** Crash reports: what failed in Althar and where in its code, masked, never what anyone wrote (main/diagnostics/crashReports.ts). */
  crashReports: onOff(true),
  /** Light or dark, or as the system is. The main process sets Electron's nativeTheme by it, and the windows follow the scheme that gives. */
  appearance,
  /** Althar's accent or the system's. */
  accent,
  /** Althar opens at login, in the background, with no window, so automations run after a restart (loginItem.ts). */
  openAtLogin: onOff(false),
  /**
   * The command line, and anything else running as the person, reaches this computer's workspace while Althar is open, over
   * its private local socket (runtime/localSocket.ts), with a socket's authority, which never speaks for them (ADR-048). On
   * unless they turned it off: a profile kept before the switch was there has no value for it, and so starts on too.
   */
  commandLine: onOff(true),
  /** The last choice to keep work running after the last window closes; an explicit Quit clears it. */
  keepWorkingOnClose: onOff(false),
  /** Off a Mac, closing the last window leaves Althar in the system tray: said once, the first time it does (quit/quit.ts). */
  inTraySaid: onOff(false),
  /** Where a link in a thread opens: beside the conversation, in the person's browser, or by address (browser/, ADR-100). */
  browserLinks: links,
  /** How long pages beside a conversation keep cookies and storage; the main process clears them at that moment (main/browser/cookies.ts). */
  browserCookies: cookies,
  /** Where new tasks' folders go, chosen in Settings; null for where the platform keeps them. Changed only through its own picker (main/places/taskFolders.ts). */
  taskFolders: folder,
  /** Where they went before, which may still hold tasks' folders: the row says how many are left in each. */
  taskFoldersEarlier: folders,
  /** Workspaces are still experimental, said once, the first time a workspace is connected or managed, in whichever window: every window's (experimental.tsx). */
  homesExperimentalSaid: onOff(false),
} as const

type Kinds = typeof PREFERENCES
export type PreferenceKey = keyof Kinds
export type AppPreferences = { readonly [K in PreferenceKey]: Kinds[K]['starts'] }

export const PREFERENCE_KEYS = Object.keys(PREFERENCES) as ReadonlyArray<PreferenceKey>

export const DEFAULT_PREFERENCES = Object.fromEntries(PREFERENCE_KEYS.map((key) => [key, PREFERENCES[key].starts])) as AppPreferences

export const isPreferenceKey = (key: unknown): key is PreferenceKey => typeof key === 'string' && Object.hasOwn(PREFERENCES, key)

/** Whether `value` is one `key` can hold. */
export const holds = <K extends PreferenceKey>(key: K, value: unknown): value is AppPreferences[K] =>
  (PREFERENCES[key].holds as (value: unknown) => boolean)(value)

/** The preferences in what a file held: each key's own value where it is one that key can hold, else where it starts. */
export const preferencesIn = (kept: Readonly<Record<string, unknown>>): AppPreferences =>
  Object.fromEntries(PREFERENCE_KEYS.map((key) => [key, holds(key, kept[key]) ? kept[key] : PREFERENCES[key].starts])) as AppPreferences

/** Whether the person asked every tool on this computer to send nothing, as consoledonottrack.com has it: usage data and crash reports are off, whatever their switches say. */
export const doNotTrack = (env: Readonly<Record<string, string | undefined>>): boolean =>
  ['1', 'true', 'yes'].includes((env.DO_NOT_TRACK ?? '').trim().toLowerCase())

/** The keys only their own controls change, never Settings' generic set (main/places/taskFolders.ts checks a folder before it is kept). */
export const OWN_CONTROL: ReadonlyArray<PreferenceKey> = ['taskFolders', 'taskFoldersEarlier']

/** Where new tasks' folders go, as the window shows it (main's main/places/taskFolders.ts). Paths shown are from ~ under home off Windows. */
export interface TaskFolders {
  /** The folder the person chose, else where they go: its full path, which opens it. */
  readonly folder: string
  /** The same, as the person knows the place. */
  readonly shown: string
  /** What the row's control says: the folder above it, then its own name (Home › Althar, Studio SSD › Althar, D: › Althar). */
  readonly crumbs: readonly [string, string]
  /** Where new tasks' folders go now, which is the default where the chosen one can't be used. */
  readonly inUse: string
  /** Where the platform keeps them: what Use the default goes back to. */
  readonly defaultFolder: string
  /** Its crumbs, so the row shows it at once as the person goes back to it. */
  readonly defaultCrumbs: readonly [string, string]
  /** Who decided: ALTHAR_WORKTREES, the person, the platform; sandboxed in the Flatpak, where only its own folder can be used. */
  readonly from: 'environment' | 'setting' | 'default' | 'sandboxed'
  /** Why the chosen folder can't be used now: new tasks' folders go to the default meanwhile. */
  readonly problem: 'missing' | 'unwritable' | null
  /** The free space and size of its disk; null where it couldn't be read. */
  readonly disk: { readonly free: number; readonly total: number } | null
  /** Earlier places that still hold tasks' folders, each with how many. */
  readonly earlier: ReadonlyArray<{ readonly folder: string; readonly count: number }>
}

/** A pick Althar won't use, with why, in a line. */
export interface TaskFoldersRefusal {
  readonly refused: string
}
