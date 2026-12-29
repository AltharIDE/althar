/*
 * Why a file doesn't show, as a code the viewer has its words for. A failure crosses from the worker by its code, so
 * the engine's own words, written for a developer, are never shown.
 */
export type FailureCode =
  /** It isn't where it was. */
  | 'gone'
  /** The workspace it is on can't be reached. */
  | 'away'
  /** It is past what can be held to show it. */
  | 'too-large'
  /** It opens by a password. */
  | 'password'
  /** The password given isn't its own. */
  | 'wrong-password'
  /** It doesn't read as the kind it is named as. */
  | 'damaged'
  /** It changed as it was read. */
  | 'changed'
  /** What reads it stopped, or took too long. */
  | 'stopped'

export class DocumentError extends Error {
  override readonly name = 'DocumentError'
  constructor(
    readonly code: FailureCode,
    detail?: string,
  ) {
    super(detail ?? code)
  }
}

/** What went wrong as the viewer says it: an engine's own error is a file it can't read. */
export const failureOf = (error: unknown): FailureCode => (error instanceof DocumentError ? error.code : 'damaged')
