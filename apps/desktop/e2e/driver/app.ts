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
export type AriaAttribute = `aria-${string}`

export interface Wait {
  /** How long it may take, in ms: the medium budget unless said. */
  readonly timeout?: number
}

export interface ShotOptions {
  readonly path: string
  /** Ends what animates before the shot, as Playwright's `animations: 'disabled'`. */
  readonly animations?: 'disabled'
}

/** Where parts are found: the window, or a part of it. */
export interface Scope {
  getByRole(role: Role, options?: RoleOptions): Loc
  getByText(text: string | RegExp, options?: TextOptions): Loc
}

/**
 * Parts of the window found as a spec says, found again each time it is used, as Playwright's locators are: an action
 * waits until there is one, showing, and fails where there are several.
 */
export interface Loc extends Scope {
  first(): Loc
  last(): Loc
  nth(index: number): Loc
  filter(options: { readonly hasText?: string | RegExp; readonly visible?: boolean }): Loc
  /** These or those, in the order the window has them. */
  or(other: Loc): Loc
  click(): Promise<void>
  /** Puts `text` in the field in place of what it held. */
  fill(text: string): Promise<void>
  /** Presses a key or a chord on the part, as Playwright's `press` does (`Enter`, `ControlOrMeta+Shift+Comma`). */
  press(chord: string): Promise<void>
  count(): Promise<number>
  isVisible(): Promise<boolean>
  textContent(): Promise<string | null>
  getAttribute(name: AriaAttribute): Promise<string | null>
  screenshot(options: ShotOptions): Promise<void>
  /** What `expect(loc)` checks, waiting as Playwright's assertions wait. */
  readonly expected: Expectations
}

export interface Expectations {
  toBeVisible(options?: Wait): Promise<void>
  toBeHidden(options?: Wait): Promise<void>
  toHaveCount(count: number, options?: Wait): Promise<void>
  toHaveText(text: string | RegExp, options?: Wait): Promise<void>
  toContainText(text: string | RegExp, options?: Wait): Promise<void>
  toHaveAttribute(name: AriaAttribute, value: string | RegExp, options?: Wait): Promise<void>
  toBeChecked(options?: Wait & { readonly checked?: boolean }): Promise<void>
}

export type Scheme = 'light' | 'dark'

/** Althar's window. */
export interface Win extends Scope {
  readonly keyboard: {
    /** A key or a chord, in Playwright's names. */
    press(chord: string): Promise<void>
    /** Types into what has focus. */
    type(text: string): Promise<void>
  }
  /** Sizes the window, and waits until it is laid out at the new size. */
  setSize(width: number, height: number): Promise<void>
  /** The system's colour scheme and motion as the window reads them, as Playwright's `emulateMedia`. */
  emulate(options: { readonly colorScheme?: Scheme; readonly reducedMotion?: 'reduce' | 'no-preference' }): Promise<void>
  /** The theme the window shows. */
  appearance(): Promise<Scheme>
  /** Once nothing moves: the launch has played over it, and every animation that ends has ended. */
  still(): Promise<void>
  screenshot(options: ShotOptions): Promise<void>
  /** The window made again from what it kept, as a page's reload. */
  reload(): Promise<void>
}

export interface LaunchOptions {
  /** The app's appearance as its profile says, not light (Electron's `colorScheme: null`). */
  readonly scheme?: 'system'
}

/** Althar, launched on a profile of its own. */
export interface App {
  readonly kind: 'electron' | 'native'
  readonly window: Win
  /** Answers the folder picker with `path`, or several, as if the person chose them. */
  chooseFolder(path: string | ReadonlyArray<string>): Promise<void>
  close(): Promise<void>
}
