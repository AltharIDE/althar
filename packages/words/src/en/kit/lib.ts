/* @althar/ui/lib. */

/** A command at a glance: what its lines leave out. */
interface GlanceWords {
  /** How many more commands there are. */
  more: (n: number) => string
  /** How many lines the whole script is; said only of more than three. */
  lines: (n: number) => string
  /** How long it is, where a line was cut short. */
  characters: (n: number) => string
}

const commandGlance: GlanceWords = {
  more: (n) => `and ${n} more`,
  lines: (n) => `${n} lines in all`,
  characters: (n) => `${n} characters in all`,
}

export const lib = { commandGlance }
