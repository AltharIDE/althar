import { Brand } from '../../foundations/brands/brands'
import { ChangeTarget, HostReach, RepositoryRole, RuntimeState } from '../../foundations/vocabulary'
import type { AccountEntry, FoundFolder } from '../../setup/Accounts/Accounts'
import type { AgentTab } from '../../setup/AgentTabs/AgentTabs'
import type { CoAuthorCommit } from '../../setup/CoAuthor/CoAuthor'
import type { ReviewSealSample } from '../../setup/ReviewSeal/ReviewSeal'
import type { ServiceConnection, ServiceOption } from '../../setup/Connections/Connections'
import type { AgentGlance, MarkGlance } from '../../setup/ControlCenter/ControlCenter'
import type { SwitchedModel } from '../../setup/ModelSwitches/ModelSwitches'
import type { HostedRepository, SetupHost } from '../../setup/ProjectSetup/ProjectSetup'
import type { MapHost, MapRepository } from '../../setup/RepositoryMap/RepositoryMap'
import type { RuntimeEntry } from '../../setup/Runtimes/Runtimes'

const CLAUDE_CODE = { id: 'claude-code', name: 'Claude Code', brand: Brand.ClaudeCode }
const CODEX = { id: 'codex', name: 'Codex', brand: Brand.Codex }
const GEMINI_CLI = { id: 'gemini-cli', name: 'Gemini CLI', brand: Brand.GeminiCli }
const OLLAMA = { id: 'ollama', name: 'Ollama', brand: Brand.Ollama }

/* What a first run finds on a typical Mac: one signed in, one signed out, one not installed. */
export const FIRST_RUN: RuntimeEntry[] = [
  { ...CLAUDE_CODE, state: RuntimeState.Ready, account: 'you@meridian.dev · Max', version: '2.4.1' },
  { ...CODEX, state: RuntimeState.SignedOut },
  { ...GEMINI_CLI, state: RuntimeState.Missing },
]

/* Nothing ready yet. */
export const NONE_READY: RuntimeEntry[] = [
  { ...CLAUDE_CODE, state: RuntimeState.SignedOut },
  { ...CODEX, state: RuntimeState.Missing },
]

/* Every state a runtime can be in, once work is running on them. */
export const EVERY_STATE: RuntimeEntry[] = [
  { ...CLAUDE_CODE, state: RuntimeState.OutOfUsage, resets: '16:00', movesTo: 'Codex' },
  { ...CODEX, state: RuntimeState.Ready, account: 'you@meridian.dev · Pro', version: '0.52.0' },
  { ...GEMINI_CLI, state: RuntimeState.SignedOut, waiting: 2 },
  { ...OLLAMA, state: RuntimeState.Outdated, version: '0.3.2', needs: '0.5' },
  { id: 'aider', name: 'Aider', state: RuntimeState.Checking },
  { id: 'amp', name: 'Amp', state: RuntimeState.Unchecked, why: 'Althar couldn’t check Amp. Its log has the details.' },
]

/* The code hosts and trackers a person can connect: GitHub signs in in the browser; Linear, Trello and Jira take a token here. */
/** The six services, as Settings lists them for Meridian on GitHub and Halyard on a company's GitLab. */
export const SERVICES: ServiceOption[] = [
  { id: 'github', name: 'GitHub', brand: Brand.GitHub, what: 'Meridian’s code is here', selfHosted: true },
  { id: 'gitlab', name: 'GitLab', brand: Brand.GitLab, what: 'Halyard’s code is on git.halyard.dev', selfHosted: true },
  { id: 'bitbucket', name: 'Bitbucket', brand: Brand.Bitbucket, selfHosted: true },
  { id: 'linear', name: 'Linear', brand: Brand.Linear, workspaces: true },
  { id: 'jira', name: 'Jira', brand: Brand.Jira, selfHosted: true },
  { id: 'trello', name: 'Trello', brand: Brand.Trello },
]

/** Signed in to GitHub, and to a company's own GitHub; Jira's token stopped working. */
export const CONNECTED: ServiceConnection[] = [
  { id: 'conn_1', service: 'github', account: 'you' },
  { id: 'conn_2', service: 'github', account: 'you', instance: 'https://git.meridian.dev' },
  { id: 'conn_3', service: 'jira', account: 'you@meridian.dev', instance: 'https://meridian.atlassian.net', needsSignIn: true },
]

/** Signed in to two of Linear's workspaces as the same person, side by side, and to GitHub. */
export const WORKSPACES: ServiceConnection[] = [
  { id: 'conn_1', service: 'github', account: 'you' },
  { id: 'conn_4', service: 'linear', account: 'you', workspace: 'Meridian' },
  { id: 'conn_5', service: 'linear', account: 'you', workspace: 'Halyard' },
]

/** Two of Linear's workspaces, as two people; the second's sign-in stopped working. */
export const WORKSPACE_TO_SIGN_IN: ServiceConnection[] = [
  { id: 'conn_1', service: 'github', account: 'you' },
  { id: 'conn_4', service: 'linear', account: 'you', workspace: 'Meridian' },
  { id: 'conn_6', service: 'linear', account: 'dana', workspace: 'Halyard', needsSignIn: true },
]

/** Codex with five accounts: its usual folder, one Althar made, one codex-profiles made that is out of usage, one signed out, and a key, billed per use, last. */
export const ACCOUNTS: AccountEntry[] = [
  {
    id: 'acc_usual',
    name: 'Personal',
    place: { kind: 'usual' },
    state: { kind: 'ready', paid: 'plan' },
    who: 'you@meridian.dev',
    plan: 'ChatGPT Pro',
  },
  {
    id: 'acc_work',
    name: 'Northwind',
    place: { kind: 'own' },
    state: { kind: 'ready', paid: 'plan' },
    who: 'dana@northwind.io',
    plan: 'ChatGPT Team',
  },
  {
    id: 'acc_client',
    name: 'Client',
    place: { kind: 'adopted', folder: '~/.codex-client', from: 'codex-profiles' },
    state: { kind: 'out', back: '14:00' },
  },
  { id: 'acc_side', name: 'side', place: { kind: 'own' }, state: { kind: 'signedOut' } },
  { id: 'acc_key', name: 'API key', place: { kind: 'own' }, state: { kind: 'ready', paid: 'key' }, who: 'OpenAI key ····4f2a' },
]

/** Folders account switchers keep Codex accounts in, not added yet. */
export const FOUND: FoundFolder[] = [
  { id: 'grant_personal', name: 'personal', folder: '~/.codex-personal', from: 'codex-profiles' },
  { id: 'grant_side', name: 'side', folder: '~/.local/share/codex-accounts/accounts/side', from: 'codex-account-switcher' },
]

/** The agents on this Mac, as Settings shows them one at a time. */
export const AGENT_TABS: AgentTab[] = [
  { ...CLAUDE_CODE, line: 'Anthropic · 2.4.1' },
  { ...CODEX, line: 'OpenAI · 0.159.3', yours: true },
  { id: 'opencode', name: 'OpenCode', brand: Brand.OpenCode, line: 'Any provider · 1.4.0' },
]

/** The same agents at a glance, in the Control Center's Agents module: one word each on where it stands. */
export const AGENT_GLANCES: AgentGlance[] = [
  { ...CLAUDE_CODE, line: 'Acme out until 14:20', tone: 'quiet' },
  { ...CODEX, line: 'Northwind signed out', tone: 'yours' },
  { id: 'opencode', name: 'OpenCode', brand: Brand.OpenCode, line: '1 account' },
]

/** Code hosts and trackers at a glance: faint where not connected, a dot where one needs signing in again. */
export const MARK_GLANCES: MarkGlance[] = [
  { id: 'github', name: 'GitHub', brand: Brand.GitHub },
  { id: 'gitlab', name: 'GitLab', brand: Brand.GitLab, faint: true },
  { id: 'bitbucket', name: 'Bitbucket', brand: Brand.Bitbucket, faint: true },
  { id: 'linear', name: 'Linear', brand: Brand.Linear, yours: true },
  { id: 'jira', name: 'Jira', brand: Brand.Jira, faint: true },
  { id: 'trello', name: 'Trello', brand: Brand.Trello, faint: true },
]

/** Codex's models. */
export const CODEX_MODELS: SwitchedModel[] = [
  { id: 'gpt-6.1-sol', name: 'GPT-6.1 Sol' },
  { id: 'gpt-5.2-codex', name: 'GPT-5.2 Codex' },
  { id: 'gpt-5-mini', name: 'GPT-5 mini' },
]

/** The line each commit gets while Althar is co-author: its GitHub account's private address, so GitHub shows its picture. */
export const CO_AUTHOR_TRAILER = 'Co-authored-by: Althar <337922799+AltharAi@users.noreply.github.com>'

/* Meridian's repositories after it is made: two on GitHub, connected, and its infrastructure on GitLab, which isn't. */
export const MAP_HOSTS: MapHost[] = [
  { id: 'github', name: 'GitHub', brand: Brand.GitHub, reach: HostReach.Connected, account: 'balazs' },
  { id: 'gitlab', name: 'GitLab', brand: Brand.GitLab, reach: HostReach.NotConnected },
]

export const MAP_MERIDIAN: MapRepository[] = [
  {
    id: 'app',
    name: 'meridian-app',
    where: '~/code/meridian-app',
    branch: 'main',
    toward: { branch: 'main', defaultBranch: 'main', branches: ['main', 'next'] },
    role: RepositoryRole.Frontend,
    tasks: 2,
    remote: { host: 'github', path: 'meridian/app', href: 'https://github.com/meridian/app' },
  },
  {
    id: 'api',
    name: 'meridian-api',
    where: '~/code/meridian-api',
    branch: 'refunds-v2',
    toward: { branch: 'main', defaultBranch: 'main', branches: ['main', 'release/2.4', 'refunds-v2'] },
    role: RepositoryRole.Service,
    tasks: 1,
    remote: { host: 'github', path: 'meridian/api', href: 'https://github.com/meridian/api' },
  },
  {
    id: 'infra',
    name: 'meridian-infra',
    where: '~/code/meridian-infra',
    branch: 'trunk',
    toward: { branch: 'trunk', defaultBranch: 'trunk', branches: ['trunk'] },
    role: RepositoryRole.Infrastructure,
    tasks: 0,
    remote: { host: 'gitlab', path: 'meridian-ops/infra', href: 'https://gitlab.com/meridian-ops/infra' },
  },
]

/* Halyard's one repository: a fork, pushing to yours, its pull requests opening on theirs. */
export const MAP_HALYARD: MapRepository[] = [
  {
    id: 'halyard',
    name: 'halyard-api',
    where: '~/code/halyard-api',
    branch: 'main',
    role: RepositoryRole.Service,
    tasks: 1,
    remote: { host: 'github', path: 'balazs/halyard-api', href: 'https://github.com/balazs/halyard-api' },
    fork: { upstream: 'halyard/api', target: ChangeTarget.Upstream },
  },
]

/** The pull request that commit went up in, reviewed twice before it opened, to show the seal on. */
export const REVIEW_SEAL_SAMPLE: ReviewSealSample = {
  title: 'Retry the checkout call with backoff',
  number: '#212',
  text: 'The checkout call failed the whole order on one dropped connection. It now retries with jittered backoff, three tries at most, and only for 502, 503 and timeouts.',
  facts: { model: 'GPT-6.1 Sol', sha: '4e1c07a', passes: 2, date: '2026-10-31' },
}

/** A commit as it went to GitHub this afternoon, from Meridian's task, to show the line on. */
export const CO_AUTHOR_COMMIT: CoAuthorCommit = {
  subject: 'Retry the checkout call with backoff',
  body: 'Wraps the upstream call in a jittered retry, three tries at most,\nand only for 502, 503 and timeouts.',
  sha: '4e1c07a',
  when: 'committed 12 minutes ago',
}

/* The code hosts a clone comes from: GitHub connected, GitLab and Bitbucket not yet. */
export const CLONE_HOSTS: SetupHost[] = [
  { id: 'github', name: 'GitHub', brand: Brand.GitHub, thing: 'repository', connected: true, how: 'In your browser' },
  { id: 'gitlab', name: 'GitLab', brand: Brand.GitLab, thing: 'project', connected: false, how: 'In your browser' },
  { id: 'bitbucket', name: 'Bitbucket', brand: Brand.Bitbucket, thing: 'repository', connected: false, how: 'With an Atlassian API token' },
]

/* Your repositories on GitHub, last pushed to first, as Meridian adds one it doesn't have yet. */
export const CLONE_REPOSITORIES: HostedRepository[] = [
  {
    id: 'gh:meridian/web',
    host: 'github',
    owner: 'meridian',
    name: 'meridian-web',
    description: 'The marketing site and docs',
    private: false,
    pushed: '2 h ago',
    like: false,
    here: null,
  },
  {
    id: 'gh:meridian/mobile',
    host: 'github',
    owner: 'meridian',
    name: 'meridian-mobile',
    description: 'iOS and Android app',
    private: true,
    pushed: 'yesterday',
    like: false,
    here: null,
  },
  {
    id: 'gh:meridian/design-tokens',
    host: 'github',
    owner: 'meridian',
    name: 'design-tokens',
    description: null,
    private: true,
    pushed: '3 days ago',
    like: false,
    here: '~/code/design-tokens',
  },
  {
    id: 'gh:balazs/dotfiles',
    host: 'github',
    owner: 'balazs',
    name: 'dotfiles',
    description: null,
    private: false,
    pushed: 'in August',
    like: false,
    here: null,
  },
]
