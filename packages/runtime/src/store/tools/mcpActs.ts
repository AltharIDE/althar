import { type McpCall, mcpArgumentsOf, mcpCallInInput } from '@althar/provider-adapters'

/*
 * What a call to one of the person's MCP servers does (ADR-097, "MCP calls
 * and the irreversible list"): whether it only reads or acts on the outside
 * world, and where it acts, whether it is one of the kinds that can't be
 * undone, which ask the person: merging or publishing, speaking for them,
 * or losing work and history. Read by the tool's name and arguments: the
 * servers people use for their hosts and trackers (GitHub's, GitLab's,
 * Linear's, Atlassian's) name their tools plainly, and any server's name for
 * a merge, a release, a deletion or a post says so too. A general `graphql`
 * or `api` tool is read by its mutation or method. What a name doesn't say
 * goes ahead, as an unreadable command does.
 */

/** The kinds of what can't be undone that an MCP call can be, as Rules lists them. */
export type McpKind = 'history' | 'publish' | 'speak'

/** The rules of a project's that keep those kinds. */
export type McpRule = 'deploy' | 'speak' | 'force-push' | 'delete-branch'

export interface McpAct {
  readonly server: string
  readonly tool: string
  /** It changes something outside: posts, merges, moves an issue. A read doesn't. */
  readonly acts: boolean
  /** One of the kinds that can't be undone, which asks the person. */
  readonly kind?: McpKind
  /** The action, as a button says it: Merge #635. */
  readonly verb: string
  /** What it did, once done: Merged #635. */
  readonly done: string
  /** What can't be taken back, in one line, for one of the kinds. */
  readonly stays?: string
  /** The rules it is kept by, for one of the kinds: what a gateway's tool passes on is kept as it is asked for directly. */
  readonly rules?: ReadonlyArray<McpRule>
  /** Where it goes, in a sentence, for one of the kinds: what a gateway passes it on to, or the host its address names. */
  readonly goes?: string
  /** The words it would post, for one that speaks for the person. */
  readonly words?: string
}

const record = (value: unknown): Readonly<Record<string, unknown>> =>
  typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Record<string, unknown>) : {}

const stringOf = (input: Readonly<Record<string, unknown>>, keys: ReadonlyArray<string>): string | undefined => {
  for (const key of keys) {
    const value = input[key]
    if (typeof value === 'string' && value.trim() !== '') return value.trim()
    if (typeof value === 'number') return String(value)
  }
  return undefined
}

/** What it acts on, as people name it: #635, DEV-188, or nothing. */
const targetOf = (input: Readonly<Record<string, unknown>>): string | undefined => {
  const number = stringOf(input, ['pull_number', 'pullNumber', 'pr_number', 'prNumber', 'issue_number', 'issueNumber', 'number', 'iid'])
  if (number !== undefined && /^\d+$/.test(number)) return `#${number}`
  const key = stringOf(input, ['identifier', 'issueId', 'issue_id', 'issueKey', 'key', 'id'])
  if (key !== undefined && /^[A-Z][A-Z0-9]+-\d+$/.test(key)) return key
  return undefined
}

/** The words a post would say, from its call's input. */
const wordsOf = (input: Readonly<Record<string, unknown>>): string | undefined =>
  stringOf(input, ['body', 'text', 'message', 'comment', 'content', 'markdown'])

/** The tool's name as words: `create_pull_request_review` is create pull request review. */
const wordsInName = (tool: string): ReadonlyArray<string> =>
  tool
    .replace(/([a-z])([A-Z])/g, '$1 $2')
    .toLowerCase()
    .split(/[^a-z0-9]+/)
    .filter((each) => each !== '')

const READS = new Set([
  'get',
  'list',
  'search',
  'read',
  'fetch',
  'find',
  'query',
  'describe',
  'view',
  'show',
  'download',
  'lookup',
  'resolve',
  'snapshot',
  'screenshot',
  'take',
  'navigate',
  'check',
])
const MERGES = new Set(['merge', 'automerge', 'enqueue'])
const PUBLISHES = new Set(['publish', 'release', 'deploy', 'tag', 'unpublish', 'destroy', 'teardown'])
const POSTS = new Set(['comment', 'comments', 'review', 'reply', 'post', 'send', 'message', 'email', 'mail', 'chat', 'notify', 'dm'])
const DELETES = new Set(['delete', 'remove', 'force', 'reset', 'archive', 'purge'])
/** What a delete or remove takes from the code itself, as opposed to a label or an assignee. */
const HISTORY = new Set(['branch', 'ref', 'repository', 'repo', 'tag', 'file', 'files', 'commit', 'project'])
const DEFAULT_BRANCHES = new Set(['main', 'master', 'trunk', 'develop'])

const capital = (words: string) => words.charAt(0).toUpperCase() + words.slice(1)

/** Whether an address names its host, `https://host/path` or `//host/path`, and isn't only a path there. */
const WHOLE = /^(?:[a-z][a-z\d+.-]*:)?[\\/]{2}/i

/**
 * The path of an API call's address, as its words may be shown and kept: never its sign-in, query or fragment, which may hold
 * a secret. One that can't be parsed has only what comes after any sign-in.
 */
const pathIn = (address: string): string => {
  if (!WHOLE.test(address)) return address.replace(/[?#].*$/s, '')
  const parsed = URL.parse(address, 'https://host')
  if (parsed !== null) return parsed.pathname
  const [, path = ''] = /^[^\\/?#]*([^?#]*)/.exec(address.replace(WHOLE, '').replace(/^.*@/s, '')) ?? []
  return path
}

/** What a call says it does: every word it is judged by, and those of them that may be shown and kept. */
interface Said {
  readonly all: ReadonlyArray<string>
  readonly shown: ReadonlyArray<string>
}

const plainly = (words: ReadonlyArray<string>): Said => ({ all: words, shown: words })

/**
 * A general call (`graphql`, `api`) read by what it sends: a mutation's name, or a method and address. It is judged by all of
 * the address, as a query may say what it does (`?action=deploy`), and said by its path alone.
 */
const generalOf = (input: Readonly<Record<string, unknown>>): Said | undefined => {
  const query = stringOf(input, ['query', 'mutation'])
  if (query !== undefined) {
    const mutation = /\bmutation\b[^{]*\{\s*([A-Za-z_]+)/.exec(query)
    return plainly(mutation === null ? [] : ['act', ...wordsInName(mutation[1]!)])
  }
  const method = stringOf(input, ['method'])?.toUpperCase()
  const path = stringOf(input, ['path', 'endpoint', 'url']) ?? ''
  if (method === undefined) return undefined
  if (method === 'GET' || method === 'HEAD') return plainly([])
  const does = ['act', ...(method === 'DELETE' ? ['delete'] : [])]
  return { all: [...does, ...wordsInName(path)], shown: [...does, ...wordsInName(pathIn(path))] }
}

/** The fields that say where an API call goes: its address, or the host it goes to. */
const ADDRESSES = ['path', 'endpoint', 'url', 'base_url', 'baseUrl', 'host', 'hostname']

/** The hosts an API call's addresses name, each with its port and never a sign-in in it: none where they are only paths. */
const hostsOf = (input: Readonly<Record<string, unknown>>): ReadonlyArray<string> =>
  ADDRESSES.flatMap((key) => {
    const address = stringOf(input, [key]) ?? ''
    const whole = WHOLE.test(address) ? address : key.startsWith('host') && address !== '' ? `https://${address}` : undefined
    const host = whole === undefined ? '' : (URL.parse(whole, 'https://host')?.host ?? '')
    return host === '' ? [] : [host]
  })

/** What a call names where it goes, as a host, a repository or a branch, only as such a name is written: never free words, nor a whole address. */
const placeOf = (input: Readonly<Record<string, unknown>>): ReadonlyArray<string> => {
  const owner = stringOf(input, ['owner'])
  const repo = stringOf(input, ['repo', 'repository'])
  const repository = owner !== undefined && repo !== undefined ? `${owner}/${repo}` : (repo ?? owner)
  const paths = ADDRESSES.flatMap((key) => {
    const [, path] =
      /(?:^|\/)((?:repos\/[\w.-]+\/[\w.-]+|projects\/[\w.%-]+)(?:\/(?:pulls|issues|merge_requests)\/\d+)?)(?:[/?#]|$)/.exec(
        pathIn(stringOf(input, [key]) ?? ''),
      ) ?? []
    return path === undefined ? [] : [path]
  })
  const named = [repository, stringOf(input, ['project', 'project_id', 'projectId']), stringOf(input, ['branch', 'ref', 'tag', 'tag_name'])]
  const shown = [...named, ...paths].filter((one) => one !== undefined && /^[\w./%-]{1,100}$/.test(one)) as ReadonlyArray<string>
  return [...new Set([...hostsOf(input), ...shown])]
}

/** The rule a call is kept by, for one of the kinds: a force push by its tool's name, where it takes away history. */
const ruleOf = ({ kind, tool }: McpAct): ReadonlyArray<McpRule> =>
  kind === undefined
    ? []
    : [kind === 'publish' ? 'deploy' : kind === 'speak' ? 'speak' : tool.toLowerCase().includes('force') ? 'force-push' : 'delete-branch']

/** Whether one act is another said with what it acts on: `Merge #7` of `Merge`, `Post on #7` of `Post it`. */
const saysMore = (one: McpAct, than: McpAct): boolean => {
  const bare = `${than.verb === 'Post it' ? 'Post on' : than.verb} `
  return one.kind === than.kind && one.verb.startsWith(bare) && /^(?:#\d+|[A-Z][A-Z0-9]+-\d+)$/.test(one.verb.slice(bare.length))
}

/** Each of a call's acts that can't be undone, once, and with what it acts on where any reading of it says that. */
const eachOf = (acts: ReadonlyArray<McpAct>): ReadonlyArray<McpAct> => {
  const lasting = acts.filter(({ kind }) => kind !== undefined)
  return lasting.filter(
    (act, at) => lasting.findIndex(({ verb }) => verb === act.verb) === at && !lasting.some((one) => saysMore(one, act)),
  )
}

/**
 * What one MCP call does, read by its server's tool and arguments: those inside the call Codex's bridge gives as its input too.
 * A gateway's tool is given a call it passes on to another server, and does what that one does where it can't be undone, up to
 * a tool that only reads, such as one that describes another.
 */
export const mcpActOf = (call: McpCall, rawInput: unknown): McpAct => {
  const act = actOf(call, rawInput)
  if (READS.has(wordsInName(call.tool)[0] ?? '')) return act
  const route: Array<string> = []
  // Everything it is read as, by the gateway's own name and by each it passes on to: any of them may be kept by a rule of its own.
  const acts = [act]
  const given = [rawInput]
  let input = rawInput
  for (let passed = mcpCallInInput(input); passed !== undefined; passed = mcpCallInInput(input)) {
    // The first may be the call itself, as Codex's bridge gives it.
    const itself = input === rawInput && passed.server === call.server && passed.tool === call.tool
    if (!itself) route.push(`${passed.server}: ${passed.tool}`)
    // By the gateway's own name too, as a general one says what it does by what it is given.
    const its = actOf(passed, input)
    acts.push(actOf(call, input), its)
    given.push(input)
    if (!itself && !its.acts) break
    input = mcpArgumentsOf(input)
  }
  const [lasting, ...others] = eachOf(acts)
  if (lasting === undefined) return act
  // A yes covers all of them, so the card says each.
  const every = [lasting, ...others]
  const and = (words: ReadonlyArray<string>) =>
    words.map((one, at) => (at === 0 ? one : one.charAt(0).toLowerCase() + one.slice(1))).join(' and ')
  const said = every.find(({ words }) => words !== undefined)?.words
  const inputs = given.map((one) => record(mcpArgumentsOf(one)))
  const places = [...new Set(inputs.flatMap(placeOf))]
  // By itself, only a call to a host says where it goes: any other goes to its server.
  const goes =
    route.length > 0
      ? `It’s passed on to ${[route.join(', then '), ...places].join(', ')}.`
      : inputs.some((one) => hostsOf(one).length > 0)
        ? `It goes to ${places.join(', ')}.`
        : undefined
  const rules = [...new Set(acts.flatMap(ruleOf))]
  return {
    ...lasting,
    server: call.server,
    tool: call.tool,
    verb: and(every.map(({ verb }) => verb)),
    done: and(every.map(({ done }) => done)),
    stays: [...new Set(every.map(({ stays }) => stays))].join(' '),
    ...(said === undefined ? {} : { words: said }),
    rules,
    ...(goes === undefined ? {} : { goes }),
  }
}

/** What a call does by its own name, and what it is given. */
const actOf = (call: McpCall, rawInput: unknown): McpAct => {
  const input = record(mcpArgumentsOf(rawInput))
  const name = wordsInName(call.tool)
  const general = name.length === 1 && (name[0] === 'graphql' || name[0] === 'api') ? generalOf(input) : undefined
  const { all: words, shown } = general ?? plainly(name)
  /** Its words as they may be said, with what it was judged by where only the rest of its address says that: a word Althar knows. */
  const saying = (...by: ReadonlyArray<string | undefined>) =>
    capital([...by.filter((word) => word !== undefined && !shown.includes(word)), ...shown].join(' '))
  const target = targetOf(input)
  const on = target === undefined ? '' : ` ${target}`
  const base = { server: call.server, tool: call.tool }
  const reads =
    general !== undefined
      ? general.all.length === 0
      : // A browser's tools act on a page on this computer, which nothing outside sees.
        words[0] === 'browser' || (words.length > 0 && READS.has(words[0]!))
  if (reads) return { ...base, acts: false, verb: saying(), done: saying() }

  if (words.some((each) => MERGES.has(each)))
    return {
      ...base,
      acts: true,
      kind: 'publish',
      verb: `Merge${on}`,
      done: `Merged${on}`,
      stays: `Its commits stay in ${stringOf(input, ['base', 'base_branch', 'into']) ?? 'the base branch'}’s history; only a revert takes them out.`,
    }
  const publishes = words.find((each) => PUBLISHES.has(each))
  if (publishes !== undefined && !shown.includes('draft'))
    return {
      ...base,
      acts: true,
      kind: 'publish',
      verb: capital(publishes) + on,
      done: saying(publishes) + on,
      stays: 'It reaches everyone at once, and what went out stays out.',
    }
  const deletes = words.find((each) => DELETES.has(each))
  const history = words.find((each) => HISTORY.has(each))
  if (deletes !== undefined && history !== undefined)
    return {
      ...base,
      acts: true,
      kind: 'history',
      verb: saying(deletes, history) + on,
      done: saying(deletes, history) + on,
      stays: 'What it takes away is gone for everyone who shares it.',
    }
  const branch = stringOf(input, ['branch', 'ref'])
  const writes = words.includes('push') || words.includes('file') || words.includes('files')
  if (writes && branch !== undefined && DEFAULT_BRANCHES.has(branch))
    return {
      ...base,
      acts: true,
      kind: 'history',
      verb: `Push to ${branch}`,
      done: `Pushed to ${branch}`,
      stays: `It’s in ${branch}’s history at once; only a revert takes it out.`,
    }
  // A draft, or a review still pending, is no one's to read yet: it posts when submitted.
  const unsent = shown.includes('draft') || (shown.includes('pending') && !words.includes('submit'))
  if (words.some((each) => POSTS.has(each)) && !unsent) {
    const said = wordsOf(input)
    return {
      ...base,
      acts: true,
      kind: 'speak',
      verb: target === undefined ? 'Post it' : `Post on ${target}`,
      done: target === undefined ? 'Posted' : `Posted on ${target}`,
      stays: 'Everyone watching it is told at once; it can’t be called back.',
      ...(said === undefined ? {} : { words: said }),
    }
  }
  return { ...base, acts: true, verb: saying() + on, done: saying() + on }
}
