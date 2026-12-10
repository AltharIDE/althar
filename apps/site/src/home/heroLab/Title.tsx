/*
 * PROTOTYPE (heroLab): the words the three heroes share. The headline as the
 * person gave it, and the line under it, a placeholder: they write the final
 * one.
 */

export const COPY = {
  title: 'The IDE for people with',
  beat: 'taste.',
  /** Placeholder: what Althar is, in one plain line. */
  line: 'A free, open-source desktop IDE for Claude Code, Codex and the other coding agents.',
} as const

/** The headline, its last word apart so a direction can set it in its own face. */
export function Title({ className }: { className?: string }) {
  return (
    <h1 className={className}>
      {COPY.title} <em>{COPY.beat}</em>
    </h1>
  )
}
