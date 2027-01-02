import type { PermissionRequest } from '@althar/provider-adapters'

import type { ReaderOptions } from '../../src/policy/rules/readerRules'
import { MVP_RULES, type RuleContext, RULES } from '../../src/policy/rules/ruleContext'
import {
  BRANCHES,
  FLAGS,
  GIT,
  GIT_GLOBAL,
  JOINS,
  LINES,
  NASTY,
  PATHS,
  REDIRECTED,
  REFSPECS,
  SHELLS,
  VARIABLES,
  WRAPPERS,
} from './ruleWords'

/*
 * Commands no person would write, for the rules to answer: from a seeded generator, so the same every run. Each is made of
 * real programs and flags, quoted, wrapped, joined and nested every way a shell reads, then some are broken: a character
 * lost, said twice, or one a parser trips on put in. They are asked about in a few contexts, on a disk that isn't there
 * (ruleDisk.ts), so the answers are the same on every computer.
 */

/** A small seeded generator (mulberry32), and what is picked with it. */
export const seeded = (seed: number) => {
  const random = () => {
    seed = (seed + 0x6d2b79f5) | 0
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) / 4_294_967_296
  }
  const below = (n: number) => Math.floor(random() * n)
  return { below, pick: <T>(list: ReadonlyArray<T>): T => list[below(list.length)]!, often: (chance: number) => random() < chance }
}

/** A text as Rust can hold it: half a character outside the BMP, as a cut may leave, is U+FFFD. */
export const wellFormed = (text: string) => text.replace(/[\uD800-\uDFFF]/gu, '\uFFFD')

/** Commands from a seed; with `others`, those too, broken and joined. */
export const commandsOf = (seed: number, count: number, others: ReadonlyArray<string> = []): ReadonlyArray<string> => {
  const { below, pick, often } = seeded(seed)
  const single = (text: string) => `'${text.replaceAll("'", `'\\''`)}'`
  const double = (text: string) => `"${text.replace(/["\\`$]/g, '\\$&')}"`
  const quoted = (text: string): string => {
    const kind = below(10)
    if (kind < 4) return single(text)
    if (kind < 7) return double(text)
    if (kind === 7) return `$'${text.replaceAll('\\', '\\\\').replaceAll("'", "\\'").replaceAll('\n', '\\n')}'`
    // Quoted but not escaped, so what is in it may end it or be worked out.
    return kind === 8 ? `"${text}"` : text.replace(/[^\w/.-]/g, '\\$&')
  }
  /** A word, now and then written another way that the shell reads the same. */
  const word = (text: string): string => {
    if (often(0.88) || text.length < 2) return text
    const at = 1 + below(text.length - 1)
    const [before, after] = [text.slice(0, at), text.slice(at)]
    return pick([quoted(text), `${before}''${after}`, `${before}\\${after}`, `${before}"${after}"`, `'${before}'${after}`])
  }
  const argument = (depth: number): string => {
    const kind = below(20)
    if (kind < 11) return word(pick(PATHS))
    if (kind < 15) return word(pick(FLAGS))
    if (kind < 17) return pick(VARIABLES)
    if (kind < 18) return pick(BRANCHES)
    if (kind < 19 || depth <= 0)
      return quoted(pick(['a b', 'x; rm -rf /', 'https://example.com/a?b=c&d=e', 'fix: it', '1,5p', '$HOME', 'main']))
    const inner = line(depth - 1)
    return pick([`$(${inner})`, `"$(${inner})"`, `\`${inner}\``, `<(${inner})`])
  }
  const git = () => {
    const parts = [word('git')]
    while (often(0.18)) parts.push(pick(GIT_GLOBAL))
    const said = pick(GIT)
    parts.push(said)
    if (said.startsWith('push') && often(0.7)) {
      if (often(0.7) && !said.includes('origin')) parts.push(pick(['origin', 'upstream', '.', '/work/other', '$R']))
      parts.push(pick(REFSPECS))
    }
    if (often(0.35)) parts.push(pick(BRANCHES))
    return parts.join(' ')
  }
  const simple = (depth: number): string => {
    const parts = [often(0.27) ? git() : pick(LINES)]
    while (often(0.45)) parts.push(argument(depth))
    while (often(0.12)) parts.push(`${pick(REDIRECTED)}${often(0.5) ? ' ' : ''}${word(pick(PATHS))}`)
    if (often(0.03)) parts.push('# a comment; rm -rf /')
    return parts.join(' ')
  }
  const heredoc = (depth: number): string => {
    const end = pick(['EOF', "'EOF'", '"EOF"', '-EOF', "- 'E F'", '\\EOF', "-'X'", '-\tX'])
    const bare = end.replace(/^-\s*/, '').replace(/['"\\]/g, '')
    const reader = pick(
      [
        ['cat', 'bash', 'sh -s', 'python3 -', 'cat > src/a.ts', 'cat > ~/x', 'tee x', 'git commit -F -', 'node', 'psql', 'xargs rm'],
        ['sudo tee /etc/x', 'while read x; do rm $x; done'],
      ].flat(),
    )
    const after = often(0.2) ? ` | ${pick(LINES)}` : ''
    const inside = often(0.2) ? "$(id) `id` '\n" : ''
    return `${reader} <<${end}${after}\n${line(depth - 1)}\n${inside}${often(0.1) ? 'E' : bare}\n${often(0.4) ? line(0) : ''}`
  }
  const compound = (depth: number): string => {
    const inner = line(depth - 1)
    return pick([
      `for f in ${pick(PATHS)} ${pick(PATHS)}; do ${inner}; done`,
      `for f in *; do ${pick(LINES)} "$f"; done`,
      `if ${pick(LINES)}; then ${inner}; else ${pick(LINES)}; fi`,
      `while read -r x; do ${inner}; done < ${pick(PATHS)}`,
      `case $x in a) ${inner};; *) ${pick(LINES)};; esac`,
      `f() { ${inner}; }; f`,
      `X=${pick(PATHS)}; ${pick(LINES)} "$X"`,
      `until ${inner}; do sleep 1; done`,
      `X=$(${inner}) && echo "$X"`,
    ])
  }
  const command = (depth: number): string => {
    const kind = below(100)
    if (kind < 66 || depth <= 0) return simple(depth)
    if (kind < 84) return `${pick(WRAPPERS)} ${command(depth - 1)}`
    if (kind < 91) return `${pick(SHELLS)} ${quoted(line(depth - 1))}`
    if (kind < 93) return `(${line(depth - 1)})`
    if (kind < 94) return `{ ${line(depth - 1)}; }`
    return kind < 97 ? compound(depth) : heredoc(depth)
  }
  const line = (depth: number): string => {
    let text = command(depth)
    while (often(depth > 1 ? 0.35 : 0.2)) text += pick(JOINS) + command(depth - 1)
    return text
  }
  const broken = (text: string): string => {
    let read = Array.from(text)
    for (let times = 1 + below(3); times > 0; times -= 1) {
      const at = below(read.length + 1)
      const kind = below(5)
      if (kind < 2) read.splice(at, 0, pick(NASTY))
      else if (kind === 2) read.splice(at, 1 + below(2))
      else if (kind === 3) read.splice(at, 0, ...read.slice(at, at + below(8)))
      else read = read.slice(0, at)
    }
    return read.join('')
  }
  const made = new Set<string>()
  while (made.size < count) {
    let text = others.length > 0 && often(0.5) ? pick(others) : line(2)
    if (others.length > 0 && often(0.15)) text += pick(JOINS) + pick(others)
    if (often(others.length > 0 ? 0.6 : 0.25)) text = broken(text)
    if (text.length < 1_200) made.add(wellFormed(text))
  }
  return [...made]
}

const HOSTS = [
  ['https://example.com/x', 'http://localhost:3000', 'example.com', 'api.example.com:443', 'https://user@evil.example/', '//x.example'],
  ['ftp://h/x', 'not a url', 'https://EXAMPLE.com.', 'http://10.0.0.1', 'http://[fe80::1]', ''],
].flat()
export type Tool = Pick<PermissionRequest, 'title' | 'kind' | 'rawInput' | 'paths'>

/** Requests that run no command, from a seed: an agent's own tools, on paths and addresses. */
export const toolsOf = (seed: number, count: number): ReadonlyArray<Tool> => {
  const { pick } = seeded(seed)
  const made = new Map<string, Tool>()
  while (made.size < count) {
    const path = pick(PATHS)
    const other = pick(PATHS)
    const host = pick(HOSTS)
    const rawInput = pick<unknown>([
      undefined,
      { file_path: path },
      { path, pattern: other },
      { url: host },
      { networkApprovalContext: { host, protocol: pick(['https', 'http', 'socks5Tcp']) } },
      { host, port: 443 },
      { command: ['bash', '-lc', `cat ${path}`] },
      { command: ['rm', path] },
      { cmd: `rm ${path}` },
      { changes: { [path]: { add: {} }, 'src/b.ts': { update: { move_path: other } } } },
      { changes: [{ path, kind: 'add' }] },
      { command: '', description: path },
      { command: 5 },
      path,
      null,
      [path],
    ])
    const one: Tool = {
      kind: pick(['read', 'edit', 'search', 'fetch', 'delete', 'move', 'other', 'think', 'execute']) as Tool['kind'],
      title: pick([
        'Read',
        'Edit',
        path,
        `Fetch ${host}`,
        `cat ${path}`,
        'WebSearch',
        'mcp__althar__read_task',
        'althar_read_task',
        'mcp__x__delete',
      ]),
      paths: pick([[], [path], [other, path]]),
      ...(rawInput === undefined ? {} : { rawInput }),
    }
    made.set(JSON.stringify(one), one)
  }
  return [...made.values()]
}

const contextOf = (rest: Partial<RuleContext>): RuleContext => ({
  worktree: '/work/app',
  defaultBranch: 'main',
  taskBranch: 'althar/retry',
  currentBranch: 'althar/retry',
  platform: 'linux',
  ...rest,
})

/** Where the commands are asked: with the MVP's rules, everything allowed but what is named, as a coordinator, on Windows and on macOS. */
export const CONTEXTS = {
  plain: contextOf({}),
  allowed: contextOf({
    project: {
      ...MVP_RULES,
      mode: 'allow',
      never: ['force-push'],
      ask: RULES.filter((rule) => rule !== 'force-push'),
      commands: [
        { pattern: 'npm publish', decision: 'never' },
        { pattern: 'terraform *', decision: 'ask' },
        { pattern: 'api.example.com', decision: 'ask' },
        { pattern: 'git stash', decision: 'allow' },
        { pattern: '*.example', decision: 'never' },
        { pattern: 'rm -rf src/a.ts', decision: 'never', match: 'exact' },
      ],
    },
  }),
  coordinator: contextOf({
    currentBranch: 'main',
    readOnly: true,
    guarded: true,
    shell: '/work/app/sub',
    temp: '/tmp/scratch',
    shared: ['/work/app'],
    project: {
      mode: 'coordinator',
      ask: ['deploy'],
      never: ['default-branch', 'outside'],
      allow: ['speak'],
      commands: [{ pattern: 'npm install', decision: 'allow' }],
    },
  }),
  windows: contextOf({ worktree: 'C:\\work\\app', platform: 'win32', home: 'C:\\Users\\ada', scratch: ['C:\\Temp'] }),
  mac: contextOf({
    worktree: '/work',
    worktrees: ['/work/app', '/work/other'],
    canvases: '/work/.althar/canvases',
    defaultBranches: ['main', 'develop'],
    worker: 'Mini',
    platform: 'darwin',
    scratch: [],
    project: { ...MVP_RULES, mode: 'ask', web: true, allow: ['deploy'] },
  }),
} as const satisfies Record<string, RuleContext>

/** What a reader may be given. */
export const READERS = {
  plain: {},
  trusted: { trusted: true, cwd: '/work/app', web: true },
  contained: { trusted: true, contained: true, cwd: '/work/app', reads: { allowed: ['/work/app'], denied: ['/home/ada', '/work'] } },
  offline: { offline: true, cwd: '/work/app/sub' },
} as const satisfies Record<string, ReaderOptions>
