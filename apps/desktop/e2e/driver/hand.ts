import type { App } from './app'

/** A person's hand on a desktop, as each display system lets a program have it (xHand.ts, waylandHand.ts). */
export interface Hand {
  /** The windows that show, by what they say they are: each by its id on the display. */
  windowsOf(named: string): ReadonlyArray<string>
  /** The pointer goes to a place in the app's window, and presses there. */
  press(app: App, x: number, y: number): void
  /** Chords in X's names (`ctrl+shift+Escape`), one after another, in whatever is in front. */
  keys(chords: ReadonlyArray<string>): void
  types(words: string): void
  /** Brings a window to the front. */
  forward(window: string): void
  inFront(app: App): boolean
  copied(): string
  copies(kind: string, what: string | Buffer): void
  /** The notifications the desktop shows: how many, all put away, and the newest pressed. */
  noticed(): number
  clearsNotices(): void
  pressNotice(): void
  /** What a launcher gives what it starts, by which that may come to the front; nothing on X, where anything may. */
  launching(): Record<string, string>
  /** Another app with a window, and what it says it is. */
  readonly other: { readonly program: string; readonly asked: ReadonlyArray<string>; readonly named: string }
}
