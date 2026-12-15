/*
 * What a locale file builds its sentences with: numbers, plurals and lists, each in that locale's own rules (Intl).
 * Each is made as it is first used, and falls back where the engine has no Intl for it, as React Native's Hermes has
 * none for plurals or lists: a client that compiles the contract there gets English's rules.
 */

/** The forms a counted phrase takes: `other` always, and whichever more the locale has (Intl.PluralRules). */
export interface PluralForms {
  readonly zero?: string
  readonly one?: string
  readonly two?: string
  readonly few?: string
  readonly many?: string
  readonly other: string
}

export interface Formats {
  /** A number as the locale writes it: 1,234. */
  readonly number: (value: number) => string
  /** The form of a phrase for a count: `plural(n, { one: '1 file', other: `${number(n)} files` })`. */
  readonly plural: (count: number, forms: PluralForms) => string
  /** Names in a sentence, as the locale joins them: a, b and c. */
  readonly list: (items: ReadonlyArray<string>, type?: 'conjunction' | 'disjunction' | 'unit') => string
}

export const formats = (tag: string): Formats => {
  let rules: Intl.PluralRules | null | undefined
  const rule = (count: number) => {
    if (rules === undefined) rules = typeof Intl.PluralRules === 'function' ? new Intl.PluralRules(tag) : null
    return rules === null ? (count === 1 ? 'one' : 'other') : rules.select(count)
  }
  return {
    number: (value) => value.toLocaleString(tag),
    plural: (count, forms) => forms[rule(count)] ?? forms.other,
    list: (items, type = 'conjunction') =>
      typeof Intl.ListFormat === 'function'
        ? new Intl.ListFormat(tag, { type }).format(items)
        : items.length < 2
          ? items.join('')
          : `${items.slice(0, -1).join(', ')} ${type === 'disjunction' ? 'or' : 'and'} ${items[items.length - 1]}`,
  }
}
