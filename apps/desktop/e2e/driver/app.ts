import type { Page } from '@playwright/test'

/*
 * The app as an end-to-end spec drives it, whichever app it is: Electron's through Playwright (electron.ts), or the
 * native app through its test driver's socket (native.ts; apps/native/crates/app/src/hooks.rs). A spec says what a
 * person does and sees in Playwright's words, finding a part by its role and name or by its text, so a spec moves
 * onto it mostly by swapping `page` for the window (docs/plans/native.md, "C3. The flows, through one driver").
 * Only what the T1 specs need is here (docs/plans/native/tests.md, 2.5).
 */

/** The roles a part is found by: ARIA's, as Playwright's `getByRole` takes them. */
export type Role = Parameters<Page['getByRole']>[0]

export interface RoleOptions {
  /** Its accessible name: a string matched whole when `exact`, else anywhere in it and in any case; or a pattern. */
  readonly name?: string | RegExp
  readonly exact?: boolean
  /** A heading's level. */
  readonly level?: number
  readonly checked?: boolean
  readonly selected?: boolean
}

export interface TextOptions {
  /** Matched whole and in its case, rather than anywhere in the text and in any case. */
  readonly exact?: boolean
}

/** The ARIA states and properties a spec reads of a part. */
export type AriaAttribute = `aria-${string}` | 'src'

export interface Wait {
  /** How long it may take, in ms: the medium budget unless said. */
  readonly timeout?: number
}

export interface ShotOptions {
  readonly path: string
  /** Ends what animates before the shot, as Playwright's `animations: 'disabled'`. */
  readonly animations?: 'disabled'
}

/** A shot of the window: whole, or `clip` of it. */
export interface WindowShotOptions extends ShotOptions {
  readonly clip?: Box
}

/** Where parts are found: the window, or a part of it. */
export interface Scope {
  getByRole(role: Role, options?: RoleOptions): Loc
  getByText(text: string | RegExp, options?: TextOptions): Loc
  /** A field by its label. */
  getByLabel(text: string | RegExp, options?: TextOptions): Loc
  getByPlaceholder(text: string | RegExp, options?: TextOptions): Loc
}

/** Where a part is, in the window's logical pixels. */
export interface Box {
  readonly x: number
  readonly y: number
  readonly width: number
  readonly height: number
}

/**
 * Parts of the window found as a spec says, found again each time it is used, as Playwright's locators are: an action
 * waits until there is one, showing, and fails where there are several.
 */
export interface Loc extends Scope {
  first(): Loc
  last(): Loc
  /** Its words set in a syntax ink, or, in the native app, itself once some of its words are. */
  inked(): Loc
  nth(index: number): Loc
  filter(options: { readonly hasText?: string | RegExp; readonly has?: Loc; readonly visible?: boolean }): Loc
  /** These or those, in the order the window has them. */
  or(other: Loc): Loc
  click(options?: Wait): Promise<void>
  /** Points at it, pressing nothing. */
  hover(): Promise<void>
  /** Gives it the keys without pressing it. */
  focus(): Promise<void>
  /** Puts `text` in the field in place of what it held. */
  fill(text: string): Promise<void>
  /** Presses a key or a chord on the part, as Playwright's `press` does (`Enter`, `ControlOrMeta+Shift+Comma`). */
  press(chord: string): Promise<void>
  /** Selects its words, as a person drags over them. */
  selectWords(): Promise<void>
  /** Types `text` key by key, after what the field holds. */
  pressSequentially(text: string): Promise<void>
  /** Files of this computer dragged from its desktop and dropped on it. */
  dropFiles(paths: ReadonlyArray<string>): Promise<void>
  /** Until it shows. */
  waitFor(options?: Wait): Promise<void>
  scrollIntoViewIfNeeded(): Promise<void>
  /** Presses it, and picks `paths`, files on disk, in the file picker it opens. */
  pickFiles(paths: ReadonlyArray<string>): Promise<void>
  /** Holds `paths`, files on disk, over it as from the file manager, until what it gives back is called: then they are let go there. */
  dragFiles(paths: ReadonlyArray<string>): Promise<() => Promise<void>>
  boundingBox(): Promise<Box | null>
  /** Each part it finds now. */
  all(): Promise<ReadonlyArray<Loc>>
  count(): Promise<number>
  isVisible(): Promise<boolean>
  isChecked(): Promise<boolean>
  textContent(): Promise<string | null>
  getAttribute(name: AriaAttribute): Promise<string | null>
  screenshot(options: ShotOptions): Promise<void>
  /** What `expect(loc)` checks, waiting as Playwright's assertions wait. */
  readonly expected: Expected
}

export interface Expectations {
  toBeVisible(options?: Wait): Promise<void>
  toBeHidden(options?: Wait): Promise<void>
  toHaveCount(count: number, options?: Wait): Promise<void>
  toHaveText(text: string | RegExp, options?: Wait): Promise<void>
  toContainText(text: string | RegExp, options?: Wait): Promise<void>
  toHaveAttribute(name: AriaAttribute, value: string | RegExp, options?: Wait): Promise<void>
  toBeChecked(options?: Wait & { readonly checked?: boolean }): Promise<void>
  toBeAttached(options?: Wait): Promise<void>
  toBeDisabled(options?: Wait): Promise<void>
  toBeEnabled(options?: Wait): Promise<void>
  /** A field that can be written in now. */
  toBeEditable(options?: Wait): Promise<void>
  toBeFocused(options?: Wait): Promise<void>
  toBeInViewport(options?: Wait): Promise<void>
  toHaveAccessibleDescription(description: string | RegExp, options?: Wait): Promise<void>
  toHaveAccessibleName(name: string | RegExp, options?: Wait): Promise<void>
  /** What a field holds. */
  toHaveValue(value: string | RegExp, options?: Wait): Promise<void>
}

/** An assertion, or that it doesn't hold. */
export interface Expected extends Expectations {
  readonly not: Expectations
}

export type Scheme = 'light' | 'dark'

/** Althar's window. */
export interface Win extends Scope {
  /** Takes the keys from whatever has them, as a click on nothing does. */
  blur(): Promise<void>
  readonly keyboard: {
    /** A key or a chord, in Playwright's names. */
    press(chord: string): Promise<void>
    /** Types into what has focus. */
    type(text: string): Promise<void>
  }
  /** The pointer, in the window's logical pixels. */
  readonly mouse: {
    move(x: number, y: number, options?: { readonly steps?: number }): Promise<void>
    down(): Promise<void>
    up(): Promise<void>
    click(x: number, y: number): Promise<void>
    wheel(x: number, y: number): Promise<void>
  }
  /**
   * Sizes the window, and waits until it is laid out at the new size. No smaller than the window's own minimum, unless
   * `below` it: as narrow as a page is beside an open panel.
   */
  setSize(width: number, height: number, options?: { readonly below?: boolean }): Promise<void>
  /** The system's colour scheme and motion as the window reads them, as Playwright's `emulateMedia`. */
  emulate(options: { readonly colorScheme?: Scheme; readonly reducedMotion?: 'reduce' | 'no-preference' }): Promise<void>
  /** The theme the window shows. */
  appearance(): Promise<Scheme>
  /** Once nothing moves: the launch has played over it, and every animation that ends has ended. */
  still(): Promise<void>
  screenshot(options: WindowShotOptions): Promise<void>
  /** What the window keeps under a key between launches (Electron's `localStorage`): what a spec puts there, a reload reads. */
  kept(key: string): Promise<string | null>
  keep(key: string, value: string): Promise<void>
  /** The window made again from what it kept, as a page's reload. */
  reload(): Promise<void>
}

/**
 * A canvas drawn as a page of its own over the window: Electron's in a view beside the window's page, the native app's in
 * its web helper, painted into the window. The window's own parts don't have what is in it.
 */
export interface Canvas {
  /** Its page's address, and the profile it keeps what it stores in; null while none shows. */
  shown(): Promise<{ readonly address: string; readonly profile: string } | null>
  /** What a script comes to in its page, run as its own scripts are. */
  run<T>(script: string): Promise<T>
  /** Loads its page again, with `script` run in it before its own. */
  reloadWith(script: string): Promise<void>
  /** A press in its page, at a point of it, as the person's mouse makes one; `panel` is the part of the window it fills. */
  press(at: { readonly x: number; readonly y: number }, panel: Loc): Promise<void>
  /** A picture of the window, or a part of it, with the canvas drawn where it shows, once it is still. */
  screenshot(options: ShotOptions, of?: Loc): Promise<void>
}

export interface LaunchOptions {
  /** The app's appearance as its profile says, not light (Electron's `colorScheme: null`). */
  readonly scheme?: 'system'
  /** A recording (a WAV) the microphone hears once, then silence, in place of the tests' tone. */
  readonly voice?: string
  /** The `althar://` link it is started on, as the system starts it on one. */
  readonly link?: string
}

/** Althar, launched on a profile of its own. */
export interface App {
  readonly kind: 'electron' | 'native'
  readonly window: Win
  readonly canvas: Canvas
  /** What went to the person's own browser. From the launch on, nothing really does. */
  outside(): Promise<ReadonlyArray<string>>
  /** Answers the folder picker with `path`, or several, as if the person chose them. */
  chooseFolder(path: string | ReadonlyArray<string>): Promise<void>
  /** Answers its save dialogs from now on with the name each offers, in `folder`. */
  saveInto(folder: string): Promise<void>
  /** The path each save dialog has offered since, in order. */
  savesOffered(): Promise<ReadonlyArray<string>>
  /** Hands it a link while it runs, as the system hands one to an app already open. */
  openLink(link: string): Promise<void>
  /** The features the window is handed on, and whether it may change them, as in a build from source. */
  features(): Promise<{ readonly accounts: boolean; readonly changes: boolean }>
  /** The files shown in the file manager since this was first asked: nothing opens for them. */
  shownFiles(): Promise<ReadonlyArray<string>>
  /** Leaves an error in the window's page that nothing catches; only Electron's window is a page. */
  readonly leaveError?: (message: string) => Promise<void>
  /** Presses an item of the app's menu: a Mac's Help › Report a problem, or Quit, whose key is Ctrl+Q off one. */
  pressMenu(id: 'report' | 'quit'): Promise<void>
  /** Kills Althar's runtime as a crash would, and waits until another runs and the window has come back on it. */
  crashRuntime(): Promise<void>
  /** Asks Althar to quit, as its menu does: answered at once, whatever it then asks. */
  quit(): Promise<void>
  /** Quits with work running, as a second Quit does: it says yes to the question the first asks. Until it has ended. */
  quitAnyway(): Promise<void>
  /** Whether its process runs. */
  running(): boolean
  /** Once its process has ended. */
  ended(): Promise<void>
  /**
   * Closes its window as the window's own button does, until it is gone; `reopening` with the Dock's icon pressed as the
   * window goes, or once it is gone.
   */
  closeWindow(options?: { readonly reopening?: 'closing' | 'destroyed' }): Promise<void>
  /** Whether its window is open. */
  windowOpen(): Promise<boolean>
  /** Opens its window from the tray: a click on Althar's mark, then its sheet's Open Althar. */
  openFromTray(): Promise<void>
  /** Whether the tray's sheet is made. */
  sheetMade(): Promise<boolean>
  /** The notifications that said Althar is in the tray, since this was first asked. */
  saidInTray(): Promise<ReadonlyArray<{ readonly title: string; readonly body: string }>>
  /** How many turns ask for this computer, or use it. */
  usingComputer(): Promise<number>
  /** Presses the Dock's icon. */
  reopen(): Promise<void>
  /** Its window opened after one closed, once there is one: what drives the app from then on. */
  windowAgain(): Promise<Win>
  /** Puts its window out of the person's way, as another app in front of it does. */
  putAway(): Promise<void>
  /** Whether its window is before the person. */
  inFront(): Promise<boolean>
  /** Starts the app again on the same profile, as a person does, and answers the code it ends with. */
  launchAgain(): Promise<number | null>
  /** Pastes a file or a folder on disk into `field`, as copied in the file manager. */
  pasteFile(field: Loc, path: string): Promise<void>
  /** The words on the system's clipboard. */
  clipboardText(): Promise<string>
  close(): Promise<void>
}
