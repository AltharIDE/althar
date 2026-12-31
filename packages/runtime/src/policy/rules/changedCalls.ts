import { isDeepStrictEqual } from 'node:util'

import { type McpCall, mcpArgumentsOf, mcpGiven, type PermissionRequest } from '@althar/provider-adapters'

import { essentials } from '../../store/tools/toolCalls'

/*
 * A call its agent said two things of (the adapters' `callSaid.ts`), no telling which is true. The rules read it as each of
 * them (`readAsSaid`), and refuse what they refuse of any. A role that only reads is refused it. Any other is refused it once
 * and told to make it again (`permissions/contradicted.ts`), and only a call that contradicts itself then too is the person's
 * to decide, on a card that says all of it (`saidWhole`), or none is shown. A card is kept in the store, so one given more
 * than the store keeps of a call (a file's contents, a post's words, a credential) is refused too.
 */

/** The most a card says of what a call was said to be: past it the call is refused, as a card that hides some of it can't be answered. */
const SHOWN = 2000

const writtenOut = (one: string) => `\\u{${one.codePointAt(0)!.toString(16)}}`

/**
 * The agent's own words on one line, no two alike shown the same: what a card wouldn't show as it is (any space but a single
 * one between words, a mark that hides or turns the rest) is written out by its code, as is a quote, which would end the words
 * early, and a backslash that would read as such a code.
 */
const plain = (words: string) => words.replace(/\\(?=u\{)|(?<=^| ) | $|(?! )[\p{C}\p{Z}\p{Default_Ignorable_Code_Point}“”]/gu, writtenOut)

/** What an input of a request's gives its tool, whole where only a tool's own arguments are shaped as a call. */
export const givenIn = (request: PermissionRequest, input: unknown): unknown => mcpGiven(input, request.inputIsCall === true)

/** Whether an input that is the call itself, `{ server, tool, arguments }`, says something beside them. */
const saysBeside = (request: PermissionRequest, input: unknown) =>
  request.inputIsCall === true &&
  mcpArgumentsOf(input) !== input &&
  Object.keys(input as object).some((key) => !['server', 'tool', 'arguments'].includes(key))

const saysNothing = (request: PermissionRequest, input: unknown) => {
  const held = givenIn(request, input)
  if (saysBeside(request, input)) return false
  return held === null || (typeof held === 'object' && Object.keys(held).length === 0)
}

/** Every input a call was given that says something, each once, and one that says nothing where it took another's place (`saidEmpty`). */
export const inputsOf = (request: PermissionRequest): ReadonlyArray<unknown> => {
  const given = [request.rawInput, ...(request.saidInputs ?? [])].filter(
    (input) => input !== undefined && (request.saidEmpty === true || !saysNothing(request, input)),
  )
  return given.filter((input, at) => given.findIndex((other) => isDeepStrictEqual(other, input)) === at)
}

/** The fields that say which change, issue, branch or repository a call acts on, or how much it reads, and how each is written: never free words. */
const NAMING: ReadonlyArray<readonly [keys: ReadonlyArray<string>, written: RegExp]> = [
  [['pull_number', 'pullNumber', 'pr_number', 'prNumber', 'issue_number', 'issueNumber', 'number', 'iid'], /^\d{1,12}$/],
  [['identifier', 'issueId', 'issue_id', 'issueKey', 'key', 'id'], /^[A-Z][A-Z0-9]{1,9}-\d{1,9}$/],
  [['owner', 'repo', 'repository', 'branch', 'base', 'base_branch', 'into', 'head', 'ref', 'tag', 'tag_name'], /^[\w./-]{1,100}$/],
  [['page', 'per_page', 'offset', 'limit', 'line', 'timeout'], /^\d{1,7}$/],
  [['method'], /^(?:GET|HEAD|POST|PUT|PATCH|DELETE)$/i],
]

const namesIt = (key: string, value: unknown) =>
  (typeof value === 'string' || typeof value === 'number') &&
  NAMING.some(([keys, written]) => keys.includes(key) && written.test(String(value)))

/** A path that may be an API's, with a host, a query or a fragment: any of them may hold a sign-in or a token, as a file's path doesn't. */
const ADDRESS = /^\s*(?:[a-z][a-z\d+.-]*:)?[\\/]{2}|[?#]/i
const holdsMore = (value: unknown): boolean => ADDRESS.test(typeof value === 'string' ? value : (JSON.stringify(value) ?? ''))

/**
 * Whether a card may say all an input holds: only what the store keeps of any call (`essentials`: its command and paths), and
 * what names the thing it acts on. The rest, such as a file's contents or a post's words, may hold a secret.
 */
const showable = (request: PermissionRequest, input: unknown): boolean => {
  const held = givenIn(request, input)
  if (saysBeside(request, input) || typeof held !== 'object' || held === null || Array.isArray(held)) return false
  const kept = essentials(held).input
  return Object.entries(held).every(
    ([key, value]) =>
      namesIt(key, value) || (isDeepStrictEqual(kept[key], value) && (key === 'command' || key === 'cmd' || !holdsMore(value))),
  )
}

/**
 * Whether a card may say all a call was called. A title is the agent's free words, which may hold a post's or a secret: only
 * the one it has now is kept with any call, and an earlier one only where its bridge named the call the same, or it is the
 * very command or path the call was given.
 */
const namesShowable = (request: PermissionRequest): boolean => {
  const saidAs = request.saidAs ?? []
  const kept = [
    ...saidAs.flatMap(({ words, titled }) => (titled === undefined || titled === request.title.trim() ? [words] : [])),
    ...request.paths,
    ...(request.saidPaths ?? []),
  ]
  return saidAs.every(({ words }) => kept.includes(words))
}

/**
 * All a contradicted call was said to be, for the person who decides it: every name, a server's tools first, and every kind,
 * input and path. Undefined where that is more than a card can say, or may (`showable`, `namesShowable`), as nothing of it may
 * be left out.
 */
export const saidWhole = (request: PermissionRequest): string | undefined => {
  const each = <T>(all: ReadonlyArray<T>) => [...new Set(all)]
  const saidAs = request.saidAs ?? []
  const named = [...saidAs.filter(({ call }) => call !== undefined), ...saidAs.filter(({ call }) => call === undefined)]
  const called = each(named.map(({ words }) => `“${plain(words)}”`))
  const kinds = each([...(request.saidKinds ?? []), request.kind])
  const given = inputsOf(request)
  const inputs = given.map((input) => plain(JSON.stringify(input)))
  const places = each([...request.paths, ...(request.saidPaths ?? [])])
  const paths = places.map((path) => `“${plain(path)}”`)
  const said = [
    ...(called.length === 0 ? [] : [`It was called ${called.join(', ')}.`]),
    ...(kinds.length < 2 ? [] : [`Its kinds: ${kinds.join(', ')}.`]),
    ...(inputs.length === 0 ? [] : [`It was given ${inputs.join(', then ')}.`]),
    ...(paths.length === 0 ? [] : [`It named ${paths.join(', ')}.`]),
  ].join(' ')
  const may =
    request.saidMore !== true &&
    said.length <= SHOWN &&
    given.every((input) => showable(request, input)) &&
    !places.some(holdsMore) &&
    namesShowable(request)
  return may ? said : undefined
}

/** Why a contradicted call asks, before all it was said to be. */
export const CHANGED_CALL =
  "The agent changed what it says this call does, and did again when told to make it anew, so Althar can't tell what it does."

/** What an agent is told of a call that contradicted itself, the first time. */
export const MAKE_AGAIN =
  'You changed what you say this call is, so Althar can’t tell what it does. Make it again as a new call, saying the same of it from start to end. If that one changes too, the person is asked.'

/** Why a call said to be more than a card can or may say is refused: the person could be shown only some of it. */
export const SAID_TOO_MUCH =
  'You said more of what this call is than Althar can show the person. Make it again as a new call, saying the same of it from start to end.'

/** Why a call said to do two things that can't be undone is refused: a yes to one could allow the other. */
export const LASTING_TWICE =
  'You said this call does more than one thing that can’t be undone, and a yes to one could allow another. Make it again as a new call, for one of them.'

/** A tool's name that says no server apart, as `github_merge_pull_request` or `merge_pull_request`. */
const BARE = /^[A-Za-z][\w./-]*$/

/** The server's tool a name is, or may be where it says no server apart; undefined for any other words. */
const toolNamed = ({ words, call }: NonNullable<PermissionRequest['saidAs']>[number]): McpCall | undefined =>
  call ?? (BARE.test(words) ? { server: words.split(/[_./-]/)[0]!, tool: words } : undefined)

/** Whether the rules may read a request as a command: by its kind, or, where it changed, by what it was said to be before. */
export const mayCommand = (request: PermissionRequest): boolean =>
  request.kind === 'execute' || request.kind === 'other' || request.changed === true

/**
 * The call as each thing it was said to be, for the rules to read: a server's tool with each input the call was given, as no
 * telling which was whose; a command, which a name on its own may be a tool's instead of; and each kind it was, with each
 * input, and every path it named.
 */
export const readAsSaid = (request: PermissionRequest): ReadonlyArray<PermissionRequest> => {
  if (request.changed !== true) return []
  const { mcp: _, serverFrom: __, ...all } = request
  // The paths are read once with each kind, and not again with each name.
  const bare = { ...all, paths: [] }
  const paths = [...new Set([...request.paths, ...(request.saidPaths ?? [])])]
  const given = inputsOf(request)
  const inputs = given.length === 0 ? [request.rawInput] : given
  const asTool = (call: McpCall, from: string | undefined) =>
    inputs.map((rawInput) => ({ ...bare, mcp: call, ...(from === undefined ? {} : { serverFrom: from }), rawInput }))
  const names = (request.saidAs ?? []).flatMap((one): ReadonlyArray<PermissionRequest> => {
    const { words, call, from } = one
    const tool = toolNamed(one)
    const command = { ...bare, kind: 'execute' as const, title: words, rawInput: { command: words } }
    return [...(call === undefined ? [command] : []), ...(tool === undefined ? [] : asTool(tool, from))]
  })
  const kinds = [...new Set([request.kind, ...(request.saidKinds ?? [])])].flatMap((kind) => [
    { ...bare, kind, paths, rawInput: undefined },
    ...inputs.map((rawInput) => ({ ...bare, kind, rawInput })),
  ])
  return [...names, ...kinds]
}
