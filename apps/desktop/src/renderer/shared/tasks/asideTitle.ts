/** The longest a task's title may be (the runtime's TITLE_LENGTH). */
export const TITLE = 60

/**
 * A title for a chat from the person's words, an aside's or one started on the home: their first line, cut at a word to fit
 * a task's title.
 */
export const asideTitle = (words: string) => {
  const line = words.trim().split('\n')[0]?.trim() ?? ''
  if (line.length <= TITLE) return line
  const cut = line.slice(0, TITLE - 1)
  return `${cut.slice(0, Math.max(cut.lastIndexOf(' '), TITLE / 2)).trimEnd()}…`
}
