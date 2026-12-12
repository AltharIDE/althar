import { SLOGAN } from '../../content/facts'

/*
 * The first screen's words: the headline, and the line beside it saying
 * what Althar is. The headline is the site's slogan, which the footer says too.
 */

export const COPY = {
  ...SLOGAN,
  /** What Althar is, in one plain line. */
  line: 'A free, open-source desktop IDE for Claude Code, Codex and the other coding agents.',
} as const

/** The headline, its last word apart, set in the page's italic. */
export function Title({ className }: { className?: string }) {
  return (
    <h1 className={className}>
      {COPY.title} <em>{COPY.beat}</em>
    </h1>
  )
}
