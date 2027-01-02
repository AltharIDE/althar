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
  /** Parts with no role of their own, by the mark the kit gives them (`data-review`), and what it says where `value` is given. */
  marked(name: `data-${string}`, value?: string): Loc
}

/** A picture as it is drawn: where it is read from, and how wide it is in itself. */
export interface PictureDrawn {
  readonly address: string
  readonly width: number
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
  /** Presses it; `trial`: only waits until it could be. */
  click(options?: Wait & { readonly trial?: boolean }): Promise<void>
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
  /** Where the first it finds is now; null where it finds none, which `boundingBox` waits for. Counted first, a part may go meanwhile. */
  boxNow(): Promise<Box | null>
  /** The part it finds now, kept in hand: whether that very part, not one made again in its place, is still there and shows. */
  held(): Promise<() => Promise<boolean>>
  /** Each part it finds now. */
  all(): Promise<ReadonlyArray<Loc>>
  count(): Promise<number>
  isVisible(): Promise<boolean>
  isChecked(): Promise<boolean>
  textContent(): Promise<string | null>
  getAttribute(name: AriaAttribute): Promise<string | null>
  /** The picture it is, once it is drawn; none while it isn't. */
  picture(): Promise<PictureDrawn | null>
  screenshot(options: ShotOptions): Promise<void>
  /** What `expect(loc)` checks, waiting as Playwright's assertions wait. */
  readonly expected: Expected
}

export interface Expectations {
  toBeVisible(options?: Wait): Promise<void>
  toBeHidden(options?: Wait): Promise<void>
  toHaveCount(count: number, options?: Wait): Promise<void>
  /** The whole of its text; or, given several, that of each part found, in order. */
  toHaveText(text: string | RegExp | ReadonlyArray<string | RegExp>, options?: Wait): Promise<void>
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
  /**
   * Does what someone else does, and says what the window has kept as it was though it is another now, or null. Nothing is
   * pressed or read meanwhile, as either would have the native app draw it all again; Electron's page keeps no frame itself.
   */
  staleAfter(does: () => Promise<unknown>): Promise<string | null>
  screenshot(options: WindowShotOptions): Promise<void>
  /** What the window keeps under a key between launches (Electron's `localStorage`): what a spec puts there, a reload reads. */
  kept(key: string): Promise<string | null>
  keep(key: string, value: string): Promise<void>
  /** The window made again from what it kept, as a page's reload. */
  reload(): Promise<void>
  /** Its name among the app's windows (`App.showing`): no other window has it, before or after. */
  name(): Promise<string>
  /** Closes it as the person does, by its close button, and waits until it is gone. */
  close(): Promise<void>
  /** Once it is gone, however it closes: asked before what closes it, awaited after. */
  closed(): Promise<void>
  /** Whose manner the bar's own buttons are drawn in, as the desktop has them. */
  buttonsLook(): Promise<string>
  /**
   * Closes it with a click on Althar's icon on the Dock arriving meanwhile: as the window starts to close, or once it is
   * gone and the app hasn't said so yet.
   */
  closeActivated(phase: 'closing' | 'destroyed'): Promise<void>
  /** How far down the conversation on show is scrolled, a task's or a project's, in px; and scrolls it there. */
  scrolled(): Promise<number>
  scrollTo(px: number): Promise<void>
  /**
   * Holds what the window sends the runtime, as a runtime too busy to answer would, until the function it gives back is
   * called; what the runtime sends still arrives. `only` holds the calls of that name alone (`TryAgain`).
   */
  holdRuntime(only?: string): Promise<() => Promise<void>>
  /** How the window's workspace is connected, and as what the workspace has it, and as which device where it is paired; this computer's is `local`. */
  connection(): Promise<{
    readonly state: 'local' | 'connecting' | 'connected' | 'disconnected'
    readonly role?: string
    readonly device?: string
  }>
  /** Picks a folder as its parts do, answered as `App.chooseFolder` says: whether the window may have one of this computer's. */
  picksFolder(): Promise<boolean>
  /** The workspaces saved, as this window's Manage workspaces lists them. */
  savedWorkspaces(): Promise<ReadonlyArray<{ readonly id: string; readonly name: string }>>
  /** Opens workspaces (`local`, or a saved one's id) in this window's place, each asked for before the one before it has drawn. */
  openWorkspaces(...ids: ReadonlyArray<string>): Promise<void>
  /** From now on, whether a part by that name shows at any moment, whatever becomes of it: said once asked. */
  watch(label: string): Promise<() => Promise<boolean>>
  /**
   * Times the next change of the part by that name, of its text or of whether it is pressed: how long, in ms, from the
   * button of the last press before it let go to the change on screen, said once it has changed.
   */
  timed(label: string, shown: 'text' | 'pressed'): Promise<() => Promise<number>>
  /** The address of what it shows (`#/projects/…`), and goes to one. */
  address(): Promise<string>
  go(address: string): Promise<void>
  /** What is held for every screen the window keeps, once what it can let go of is gone, in MB, and its parts. */
  memory(): Promise<{ readonly heapMB: number; readonly nodes: number }>
  /** Opens a saved workspace in a window of its own, beside this one. */
  openApart(workspaceId: string): Promise<void>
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
  /** With the person's own agents, home and PATH (support.ts, `ownEnv`), in place of the specs' fake ones: for a spec run by hand. */
  readonly own?: boolean
  /** Another build of the app than this checkout's: Electron's folder with its package.json, or the native program. */
  readonly build?: string
  /** Device pixels to a logical one, as a screen of that density has: the display's own otherwise. On Linux alone for the native app. */
  readonly scale?: number
}

/** A notification as the system would show it. */
export interface Notified {
  readonly title: string
  readonly body: string
  /** It makes no sound of the system's own. */
  readonly silent: boolean
}

/**
 * What reaches the person outside the window, caught rather than given to the system: not every desktop shows it.
 */
export interface Attention {
  /** Catches it from now on, on a computer plugged in until `power` says. */
  catch(): Promise<void>
  /** The person is in another app, whatever window the display says is in front; or back in Althar's. */
  away(is: boolean): Promise<void>
  /** Each notification shown since it was caught. */
  notifications(): Promise<ReadonlyArray<Notified>>
  /** Clicks the last one, or the last of a title. */
  click(title?: string): Promise<void>
  /** The count on the Dock or the launcher; none until it is set. */
  count(): Promise<number | null>
  /** How many holds keep this computer awake. */
  holds(): Promise<number>
  power(source: 'battery' | 'mains'): Promise<void>
}

/** The app's menu, a Mac's bar; elsewhere there for its keys alone. */
export interface AppMenu {
  /** Its menus, by their labels. */
  labels(): Promise<ReadonlyArray<string>>
  /** Whether a window shows a bar of them. */
  bar(): Promise<boolean>
}

/** Althar's mark in the menu bar or the tray (`ALTHAR_FAKE_TRAY` stands in for a desktop's). */
export interface Tray {
  /** Clicks the mark, and gives the sheet it opens once it shows. */
  click(): Promise<Win>
  /** Whether a screen of this computer has a notch, which the island goes round. */
  notch(): Promise<boolean>
  /** The island, where it is made. */
  island(): Promise<Win | undefined>
}

/** Althar, launched on a profile of its own. */
export interface App {
  readonly kind: 'electron' | 'native'
  /** The window it opened on. */
  readonly window: Win
  readonly canvas: Canvas
  /** The window that opens as `act` is done: a workspace's, which may take another's place. */
  opening(act: () => Promise<void>): Promise<Win>
  /** The names of Althar's windows, those parked behind another among them, sorted. */
  windows(): Promise<ReadonlyArray<string>>
  /** The names of the windows that show, sorted: a workspace's window parked behind another's isn't one. */
  showing(): Promise<ReadonlyArray<string>>
  /** Answers the folder picker with `path`, or several, as if the person chose them. */
  chooseFolder(path: string | ReadonlyArray<string>): Promise<void>
  /** Catches the pages opened outside, in the browser, rather than opening them. */
  catchOutside(): Promise<void>
  /** Those opened since last asked, once caught. */
  outside(): Promise<ReadonlyArray<string>>
  /** Catches what the bar's buttons ask of the window, keeping whether it is maximized: a test's display has no window manager. */
  catchButtons(): Promise<void>
  buttons(): Promise<ReadonlyArray<'minimize' | 'maximize' | 'unmaximize'>>
  /** Presses the window's own close, on its last window, until the window has gone and the app with it, as it means to. */
  pressClose(): Promise<void>
  readonly attention: Attention
  readonly menu: AppMenu
  readonly tray: Tray
  /** The runtime's process; none while none runs. */
  runtimePid(): Promise<number | undefined>
  /** Ends what connects this computer to a workspace elsewhere, as a network that drops does. */
  dropConnection(): Promise<void>
  /** The computer loses its connection, or has it back, as the system says it: for the runtime and for the window. */
  online(is: boolean): Promise<void>
  /** The computer goes to sleep, or wakes, as the system says it. */
  power(phase: 'suspend' | 'resume'): Promise<void>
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
  /** Presses an item of the app's menu: a Mac's Help › Report a problem, or Quit, whose key is Ctrl+Q off one; or Workspaces. */
  pressMenu(id: 'report' | 'quit' | 'workspaces'): Promise<void>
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
  /** Whether a window of its is open. */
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
  /** Althar's window once one is open: the one it opened on, or one opened since that closed, which drives the app from then on. */
  windowAgain(): Promise<Win>
  /** Puts its windows out of the person's way, as another app in front of it does. */
  putAway(): Promise<void>
  /** Whether a window of its is before the person. */
  inFront(): Promise<boolean>
  /** Starts the app again on the same profile, as a person does or, on a link, as the system does, given `more` of its environment; answers the code it ends with. */
  launchAgain(link?: string, more?: Record<string, string>): Promise<number | null>
  /** Pastes a file or a folder on disk into `field`, as copied in the file manager. */
  pasteFile(field: Loc, path: string): Promise<void>
  /** The words on the system's clipboard. */
  clipboardText(): Promise<string>
  close(): Promise<void>
}
