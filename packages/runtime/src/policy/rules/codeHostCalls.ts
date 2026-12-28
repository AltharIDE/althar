import { programNameOf, subcommandsOf } from './programTables'
import { type Kept, kept, type RuleId } from './ruleContext'
import { REDIRECTS } from './shellCommands'

/*
 * What a call to a code host's command line, `gh` or `glab`, does that can't be undone, and what an agent never does
 * there. Unknown operations run (ADR-097).
 */

/** The flags of `gh` and `glab` that take no value, so a `--help` after one is no value of it. */
const FLAGS_ALONE = new Set(
  `--approve --request-changes --squash --merge --rebase --auto --auto-merge --disable-auto --admin --delete-branch
  --remove-source-branch --draft --prerelease --generate-notes --verify-tag --clobber --cleanup-tag --fill --fill-first --fill-verbose
  --web --yes --paginate --slurp --silent --include`.split(/\s+/),
)

/**
 * Whether a call only shows its help, or its version: a `--help` or `--version` that is a flag of its own. Not where it
 * could be the value of the flag before it (`--body --help`) or where the output goes, stands after `--`, is turned off
 * again (`--help=false`), or where the shell could make any of those of a word (`$MORE`): then the call is read as made.
 */
const onlyHelps = (words: ReadonlyArray<string>): boolean => {
  const at = words.findIndex((word, index) => {
    const before = words[index - 1] ?? ''
    return (
      (word === '--help' || word === '--version') &&
      !REDIRECTS.includes(before) &&
      (!before.startsWith('-') || before.includes('=') || FLAGS_ALONE.has(before))
    )
  })
  if (at === -1 || words.slice(0, at).includes('--')) return false
  return !words.some((word) => /[$`*?[{]/.test(word) || /^-(?:-help|[A-Za-z]*h)=/.test(word))
}

/** A call to `gh` or `glab`. */
interface HostCall {
  /** Whether it is one of these commands' actions, by any reading of its words: `is(['pr', 'mr'], ['merge'])`. */
  readonly is: (commands: ReadonlyArray<string>, actions: ReadonlyArray<string>) => boolean
  /** Its words as one line. */
  readonly line: string
  /** The methods a call to its API goes by that change something; none for one that only reads, or for any other call. */
  readonly methods: ReadonlyArray<string>
}

/**
 * The methods a call to `api` names, in upper case: every one, as the next word, after `=` or joined to `-X`, as any that
 * changes something counts, whichever comes last.
 */
const methodsIn = (words: ReadonlyArray<string>): ReadonlyArray<string> =>
  words.flatMap((word, at) => {
    const method = /^(?:-i*X|--method)$/.test(word) ? words[at + 1] : /^(?:-i*X=?|--method=)(.*)$/s.exec(word)?.[1]
    return method === undefined ? [] : [method.toUpperCase()]
  })

/** What gives a call to `api` a body, which makes it a POST where it names no method. */
const GIVES_FIELDS = /^-i*[fF]|^--(?:field|raw-field|input|form)(?:=|$)/

/** The call a command makes; none for any other program, or one that only asks for help. */
const hostCallOf = (words: ReadonlyArray<string>): HostCall | undefined => {
  if (!['gh', 'glab'].includes(programNameOf(words)) || onlyHelps(words)) return undefined
  const runs = subcommandsOf(words)
  const named = methodsIn(words)
  const methods = named.length === 0 && words.some((word) => GIVES_FIELDS.test(word)) ? ['POST'] : named
  return {
    is: (commands, actions) => runs.some(([command, action]) => commands.includes(command) && actions.includes(action)),
    line: words.join(' '),
    methods: runs.some(([command]) => command === 'api') ? methods.filter((method) => method !== 'GET' && method !== 'HEAD') : [],
  }
}

/** What of a call to a code host the rules keep for the person: what can't be undone. */
export const hostKinds = (words: ReadonlyArray<string>): ReadonlyArray<Kept> => {
  const call = hostCallOf(words)
  if (call === undefined) return []
  const { is, line, methods } = call
  const lasting = (reason: string, rule: RuleId) => [kept(reason, rule, 'irreversible')]
  const publish = (reason: string) => lasting(reason, 'deploy')
  const speak = () => lasting('Speaking for the person always asks.', 'speak')
  if (is(['auth'], ['token'])) return lasting('Exporting credentials always asks.', 'outside')
  if (is(['pr', 'mr'], ['merge'])) return publish('Merging always asks.')
  if (is(['release'], ['create', 'upload', 'delete'])) return publish('Publishing or deleting a release always asks.')
  if (is(['pr', 'mr', 'issue'], ['create', 'comment', 'review', 'note'])) return speak()
  if (is(['issue'], ['delete'])) return publish('Deleting work on the host always asks.')
  if (is(['release'], ['edit']) && /(?:^|\s)--draft(?:=|\s+)false(?:\s|$)/.test(line)) return publish('Publishing a release always asks.')
  if (is(['repo'], ['delete'])) return publish('Deleting a repository always asks.')
  if (methods.length === 0) return []
  if (/\/(merge|merges|releases)(?:\/|\s|$)|mergePullRequest|createRelease|deleteRepository/.test(line))
    return publish('Publishing, merging or teardown always asks.')
  if (
    /\/(comments|reviews)(?:\/|\s|$)|addComment|addPullRequestReview|createIssue/.test(line) ||
    (methods.includes('POST') && /\/(issues|pulls)(?:\s|$)/.test(line))
  )
    return speak()
  // A ref written through the API moves a branch or makes a tag: git's own guard never sees it.
  if (/\brefs\/tags\b/.test(line)) return publish('Publishing a tag always asks.')
  if (/\brefs\b/.test(line) && /\/(git\/)?refs(?:\/|\s|$)/.test(line))
    return lasting('Moving a branch or tag on the host always asks.', 'delete-branch')
  if (methods.includes('DELETE') && /(^|\/|\s)(repos|refs|branches)\//.test(line))
    return lasting('Deleting remote work always asks.', 'delete-branch')
  return []
}

/** What an agent never does on the person's code host: approve its own work or widen what the host lets agents do. */
const SELF_APPROVAL_REFUSED = "An agent doesn't approve its own work or widen what the host lets agents do. The person does that."

/** Whether a call that changes something through `api` approves the agent's own work or widens access, as its line says. */
const vouchesOrWidens = (line: string): boolean =>
  // An approval, a commit status or a check run is the agent vouching for its own work, by REST, `glab`'s own path or GraphQL.
  (/\bpulls\/[^/\s]+\/reviews\b/.test(line) && /APPROVE|--approve/.test(line)) ||
  (/\b(addPullRequestReview|mergeRequestApprove|mergeRequestAccept)\b/.test(line) && /approve/i.test(line)) ||
  /\bmerge_requests\/[^/\s]+\/approve\b/.test(line) ||
  /\b(statuses|check-runs|check-suites|createCommitStatus|createCheckRun|commitStatusCreate)\b/.test(line) ||
  // Protection, collaborators, secrets and a public visibility widen what the host lets agents do.
  /\bbranches\/[^/\s]+\/protection\b|BranchProtectionRule|\bprotected_(branches|tags|environments)\b/.test(line) ||
  /\bcollaborators\b|\bmembers\b|\bdeploy_(tokens|keys)\b|\baccess_tokens\b|\bvariables\b|\bactions\/(permissions|secrets)\b|\bdependabot\/secrets\b|\bcodespaces\/secrets\b|\bci\/variables\b/.test(
    line,
  ) ||
  /"visibility"\s*:\s*"public"|visibility(?:=|":\s*"?)public|--visibility(?:=|\s+)public/.test(line)

/** Why a `gh`/`glab` call is refused rather than asked: it would approve the agent's own work or widen access (ADR-097). */
export const hostRefusedReason = (words: ReadonlyArray<string>): string | undefined => {
  const call = hostCallOf(words)
  if (call === undefined) return undefined
  const { is, line, methods } = call
  const refused =
    (is(['pr', 'mr'], ['review']) && /(?:^|\s)--approve(?:=|\s|$)/.test(line)) ||
    // GitLab approves with a command of its own, and a merge request's approval is the same self-approval.
    is(['mr'], ['approve']) ||
    is(['secret', 'variable'], ['set']) ||
    (is(['repo'], ['edit']) && /(?:^|\s)--visibility(?:=|\s+)public(?:\s|$)/.test(line)) ||
    (methods.length > 0 && vouchesOrWidens(line))
  return refused ? SELF_APPROVAL_REFUSED : undefined
}
