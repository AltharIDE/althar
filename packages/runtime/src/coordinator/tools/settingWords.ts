/*
 * A change to a setting, said in plain words (ADR-097). Lists and objects are
 * diffed, never printed: what a line says is what moved, `Added force-push to
 * Never` or `Turned on Kimi K3.1 Pro in OpenCode`, with real names. A setting
 * may say its own words (the agents' models do); every other is said by the
 * generic diff here. The same words go on the thread's line, in the answer to
 * the agent that made the change and, through the card, in Settings.
 */

/** The names a setting's ids go by on screen. */
export interface Names {
  /** An agent, by its id: Codex, OpenCode. */
  readonly agent: (agentId: string) => string
  /** A model of an agent, by its id: GPT-6 Luna, Kimi K3.1 Pro. */
  readonly model: (agentId: string, model: string) => string
  /** The accounts there are of an agent, by their ids. */
  readonly accounts: (agentId: string) => ReadonlyArray<string>
}

export const plainNames: Names = { agent: (id) => id, model: (_agent, model) => model, accounts: () => [] }

type Plain = Readonly<Record<string, unknown>>

const isMap = (value: unknown): value is Plain => value !== null && typeof value === 'object' && !Array.isArray(value)

/** The longest a value is let run in a line, so one long word never fills it. */
const LONGEST = 60

const clip = (text: string) => (text.length > LONGEST ? `${text.slice(0, LONGEST - 1)}…` : text)

/*
 * What a person can't see, or that moves what they see: controls, line breaks, and the format characters that hide or turn
 * text around. `\s` but for a plain space.
 */
const UNSEEN =
  /[\u180b-\u180f]|[\ufe00-\ufe0f]|[\p{Cc}\u00ad\u061c\u115f\u1160\u200b-\u200f\u2028-\u202e\u2060-\u206f\u3164\ufeff\uffa0\ufff0-\ufffb\u{e0000}-\u{e0fff}]|[^\S ]/gu

/** Words an agent wrote, with what can't be seen in them written out: a card's reader says yes to what they read. */
export const seen = (words: string): string => words.replace(UNSEEN, (one) => `\\u{${one.codePointAt(0)!.toString(16)}}`)

/** A value as a line says it: on or off, none, a list's items, an object's pairs, or as it is; never as JSON, and cut short. */
export const inWords = (value: unknown): string => clip(wordsOf(value))

const wordsOf = (value: unknown): string => {
  if (value === true) return 'on'
  if (value === false) return 'off'
  if (value === null || value === undefined) return 'none'
  if (typeof value === 'string') return value
  if (typeof value === 'number' || typeof value === 'bigint') return String(value)
  if (Array.isArray(value)) return value.length === 0 ? 'none' : value.map((one) => itemWords(one)).join(', ')
  if (isMap(value)) {
    const pairs = Object.entries(value).map(([key, one]) => `${key}: ${wordsOf(one)}`)
    return pairs.length === 0 ? 'none' : pairs.join(', ')
  }
  // A function or a symbol is no setting's value.
  return ''
}

/**
 * One item of a list: a name as it is, a command rule as its scope and what it decides (an exact rule holds for that
 * command alone, any other for every command that starts with its pattern, so moving between them reads as a change),
 * any other object by its values.
 */
const itemWords = (item: unknown, shown = false): string => {
  if (isMap(item) && typeof item['pattern'] === 'string' && typeof item['decision'] === 'string') {
    // Only the pattern is cut short in a line, never its scope or its decision, which tell one rule from another.
    const pattern = shown ? clip(item['pattern']) : item['pattern']
    return item['match'] === 'exact'
      ? `the command ${pattern}, exactly (${item['decision']})`
      : `commands starting with ${pattern} (${item['decision']})`
  }
  if (isMap(item)) return Object.values(item).map(wordsOf).join(' ')
  return wordsOf(item)
}

/** An item as a line says it: cut short, a rule by its pattern alone. */
const itemShown = (item: unknown) => (isMap(item) && typeof item['pattern'] === 'string' ? itemWords(item, true) : clip(itemWords(item)))

const same = (a: unknown, b: unknown) => JSON.stringify(a ?? null) === JSON.stringify(b ?? null)

/**
 * What changed between two values of one setting, in words, a line for each thing: an item added to or taken out of a
 * list, a key of an object that moved (down to what it holds), or a plain value's before and after. `whole` says the
 * value given replaces what was there, so a key it leaves out is taken out; otherwise a map names only the keys it
 * changes, and the rest stay. A map set to none takes out every key it had, and one that was none puts each in.
 */
export const changesOf = (label: string, before: unknown, after: unknown, whole = false): ReadonlyArray<string> => {
  if (same(before, after)) return []
  const none = (value: unknown) => value === null || value === undefined
  const items = (value: unknown) => (Array.isArray(value) ? (value as ReadonlyArray<unknown>) : [])
  if (Array.isArray(after) || Array.isArray(before)) {
    if ((Array.isArray(after) || none(after)) && (Array.isArray(before) || none(before))) {
      const wasWords = new Set(items(before).map((one) => itemWords(one)))
      const nowWords = new Set(items(after).map((one) => itemWords(one)))
      return [
        ...items(after)
          .filter((one) => !wasWords.has(itemWords(one)))
          .map((one) => `Added ${itemShown(one)} to ${label}`),
        ...items(before)
          .filter((one) => !nowWords.has(itemWords(one)))
          .map((one) => `Removed ${itemShown(one)} from ${label}`),
      ]
    }
  } else if ((isMap(after) || none(after)) && (isMap(before) || none(before))) {
    const was = isMap(before) ? before : {}
    const now = isMap(after) ? after : {}
    // None replaces the whole of what was there; a map given whole does too.
    const keys = [...Object.keys(now), ...(whole || none(after) ? Object.keys(was).filter((key) => !(key in now)) : [])]
    return keys.flatMap((key) => changesOf(`${label} › ${key}`, was[key], now[key], whole))
  }
  return [`${label}: ${inWords(before)} → ${inWords(after)}`]
}

/** The words an agent's models are told in: Turned on GPT-6 Luna in Codex. */
export const modelsTurnedOff = (before: unknown, after: unknown, names: Names): ReadonlyArray<string> => {
  const agentsAfter = isMap(after) ? after : {}
  const agentsBefore = isMap(before) ? before : {}
  const list = (value: unknown) => (Array.isArray(value) ? value.map(String) : [])
  return Object.entries(agentsAfter).flatMap(([agentId, now]) => {
    const was = new Set(list(agentsBefore[agentId]))
    const off = new Set(list(now))
    return [
      ...[...off].filter((model) => !was.has(model)).map((model) => `Turned off ${names.model(agentId, model)} in ${names.agent(agentId)}`),
      ...[...was].filter((model) => !off.has(model)).map((model) => `Turned on ${names.model(agentId, model)} in ${names.agent(agentId)}`),
    ]
  })
}

/** The agents turned off as a whole, as a list of their ids: Turned OpenCode off; Turned Codex on. */
export const agentsTurnedOff = (before: unknown, after: unknown, names: Names): ReadonlyArray<string> => {
  const list = (value: unknown) => new Set(Array.isArray(value) ? value.map(String) : [])
  const [was, now] = [list(before), list(after)]
  return [
    ...[...now].filter((agentId) => !was.has(agentId)).map((agentId) => `Turned ${names.agent(agentId)} off`),
    ...[...was].filter((agentId) => !now.has(agentId)).map((agentId) => `Turned ${names.agent(agentId)} on`),
  ]
}

/** Default efforts, by "agent/model": Default effort for Claude Opus 5.5: high → xhigh. */
export const defaultEfforts = (before: unknown, after: unknown, names: Names): ReadonlyArray<string> => {
  const was = isMap(before) ? before : {}
  return Object.entries(isMap(after) ? after : {}).flatMap(([key, effort]) => {
    if ((was[key] ?? null) === (effort ?? null)) return []
    const at = key.indexOf('/')
    const model = at > 0 ? names.model(key.slice(0, at), key.slice(at + 1)) : key
    return [`Default effort for ${model}: ${inWords(was[key])} → ${inWords(effort)}`]
  })
}

const listOf = (value: unknown, agentId: string): ReadonlyArray<string> => {
  const list = isMap(value) ? value[agentId] : undefined
  return Array.isArray(list) ? list.map(String) : []
}

/** Whether an agent's work runs on every account it has: a list that names none that is there lets in all of them. */
const everyAccount = (only: unknown, agentId: string, names: Names) => {
  const there = names.accounts(agentId)
  return !listOf(only, agentId).some((id) => there.includes(id))
}

/** The agents whose accounts a change says something else of. */
const accountsMoved = (before: unknown, after: unknown) =>
  [...new Set([...Object.keys(isMap(after) ? after : {}), ...Object.keys(isMap(before) ? before : {})])].filter(
    (agentId) => !same(isMap(before) ? before[agentId] : null, isMap(after) ? after[agentId] : null),
  )

/** Whether a change to the accounts work runs on leaves an agent with none that is there, which lets in every one. */
export const letsInEveryAccount = (before: unknown, after: unknown, names: Names): boolean =>
  accountsMoved(before, after).some((agentId) => everyAccount(after, agentId, names))

/**
 * The accounts an agent's work runs on, by agent: what a list lets in, not only what it holds. One that names no account
 * that is there says every account, as that is what it comes to.
 */
export const onlyAccounts =
  (label: string) =>
  (before: unknown, after: unknown, names: Names): ReadonlyArray<string> =>
    accountsMoved(before, after).flatMap((agentId) => {
      const of = `${label} › ${agentId}`
      const words = (only: unknown) => {
        const list = listOf(only, agentId)
        if (!everyAccount(only, agentId, names)) return inWords(list)
        return list.length === 0 ? 'every account' : `every account, as ${inWords(list)} isn’t there`
      }
      const [was, now] = [words(before), words(after)]
      if (was === now) return [`${of}: ${now}`]
      if (everyAccount(before, agentId, names) || everyAccount(after, agentId, names)) return [`${of}: ${was} → ${now}`]
      return changesOf(of, listOf(before, agentId), listOf(after, agentId))
    })

/** A change's lines for the agent that made it: the first few, then how many more, so a hundred models never run on. */
export const said = (lines: ReadonlyArray<string>, most = 8): string =>
  lines.length <= most ? lines.join('; ') : `${lines.slice(0, most).join('; ')}; and ${lines.length - most} more`
