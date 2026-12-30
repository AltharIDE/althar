/** An apostrophe is quoted with no backslash, which the rules read as a folder's separator on Windows. */
const quoteWord = (word: string) => (/^[\w@%+=:,./-]+$/.test(word) ? word : `'${word.replaceAll("'", `'"'"'`)}'`)

/** A command an agent gives, as the line a shell would read it from: given word by word, each word stays whole. */
export const commandLineOf = (command: unknown): string | undefined => {
  if (typeof command === 'string') return command
  if (Array.isArray(command) && command.every((part) => typeof part === 'string')) return command.map(quoteWord).join(' ')
  return undefined
}
