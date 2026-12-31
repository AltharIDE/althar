/* features/connections: code hosts and trackers, and the walk in to one. */

import { formats } from '../../../formats'

const { list, number, plural } = formats('en-GB')

/** A repository's owner, from its owner/name. */
const ownerName = (path: string) => path.split('/', 1).join('')
/** The owners of some repositories, each once. */
const ownersOf = (paths: ReadonlyArray<string>) => list([...new Set(paths.map(ownerName))])

/** Repositories by name, two at most; more, as a count. */
const named = (paths: ReadonlyArray<string>) => (paths.length <= 2 ? list(paths) : `${number(paths.length)} repositories`)

/** Repositories in a step's words: two at most by name; more, counted. */
const these = (paths: ReadonlyArray<string>) => (paths.length <= 2 ? list(paths) : `these ${number(paths.length)}`)

/** Projects by name, two at most; more, as a count. */
const projectsWords = (projects: ReadonlyArray<string>) => (projects.length <= 2 ? list(projects) : `${number(projects.length)} projects`)

/** A product's name for what it opens: pull requests, or GitLab's merge requests. */
const changes = (product: string) => (product === 'gitlab' ? 'merge requests' : 'pull requests')

/** The walk in to a service (ConnectFlow). */
const connectFlow = {
  connect: (service: string) => `Connect ${service}`,
  again: (service: string) => `Sign in to ${service} again`,
  ways: (service: string) => `Ways to connect ${service}`,
  for: (projects: ReadonlyArray<string>) => `For ${projectsWords(projects)}`,
  forRepositories: (projects: ReadonlyArray<string>, repositories: ReadonlyArray<string>, host: string | null) =>
    `For ${projectsWords(projects)}: ${list(repositories)}${host === null ? '' : ` on ${host}`}`,
  forMany: (projects: ReadonlyArray<string>, count: number) => `For ${projectsWords(projects)}: ${number(count)} repositories`,
  hostsFor: 'Pull requests, their checks and review comments',
  trackersFor: 'Issues become tasks, and tasks move their issues',
  kept: (where: string) => `Kept encrypted on ${where}`,
  stopped: 'Its token stopped working.',
  anotherWay: 'Another way',
  ownServer: 'On a company’s own server',
  reading: 'Finding the ways in',

  /* the ways in */
  continueWith: (service: string) => `Continue with ${service}`,
  approveThenLet: (owner: string) => `Approve in your browser, then let Althar into ${owner}`,
  approve: 'Approve in your browser',
  inYourBrowser: (host: string) => `${host}, in your browser`,
  useCli: (tool: string) => `Use ${tool}’s sign-in`,
  cliHere: (account: string, where: string) => `Signed in as ${account} on ${where}`,
  cliAt: (host: string, account: string) => `Signed in to ${host} as ${account}`,
  makeToken: 'Make a token',
  tokenPage: (service: string) => `On ${service}’s token page, opened filled in`,
  atlassianToken: 'An Atlassian API token',
  atlassianLine: 'Made on your Atlassian account, with your account’s email',
  newToken: 'A new token',
  madeOn: (host: string) => `Made on ${host}`,
  linearKey: 'A personal API key',
  linearLine: 'Made in Linear’s settings',
  clickupToken: 'A personal API token',
  clickupLine: 'Made in ClickUp’s settings, under Apps',
  trelloKey: 'A Power-Up key and a token',
  trelloLine: 'A key of yours on Trello, then a token you allow for it',
  serverLine: (project: string) => `${project}’s server, from its remote`,
  site: 'Its site',
  siteLine: 'Jira Cloud or Data Center, by its address',

  /* the browser */
  typeCode: (service: string) => `Type this code on ${service}`,
  codeOpen: (page: string) => `Type it on ${page}, then Authorize Althar.`,
  waitingApprove: (minutes: number | null) =>
    minutes === null ? 'Waiting for you to approve' : `Waiting for you to approve · the code lasts ${number(minutes)} min`,
  openAgain: 'Open the page again',
  tryAgain: 'Try again',
  letIn: (owner: string) => `Let Althar into ${owner}`,
  /** `login` and `owner` are set apart, in bold. */
  notInstalled: <T>(login: T, projects: ReadonlyArray<string>, owner: T) => [
    'Signed in as ',
    login,
    '. ',
    `${projectsWords(projects)}’s repositories belong to `,
    owner,
    ', where Althar isn’t installed yet.',
  ],
  install: (owner: string) => `Install Althar on ${owner}`,
  installIt: 'Install Althar',
  /** `pick` draws the step that picks the repositories, with their list under it past two. */
  installSteps: <T>(repositories: ReadonlyArray<string>, pick: (line: string) => T) => [
    'Choose Only select repositories.',
    pick(`Pick ${these(repositories)}.`),
    'Install.',
  ],
  waitingFor: (who: string) => `Waiting for ${who}`,
  ownersApprove: (owner: string) => `If you don’t own ${owner}, its owners approve it first.`,
  approveOn: (service: string) => `Approve Althar on ${service}`,
  approveOpen: (product: string, host: string) =>
    product === 'trello' ? 'Sign in with your Trello account, then Accept.' : `Pick your workspace on ${host}, then Approve.`,
  copyLink: 'Copy the link for another browser',

  /* gh's or glab's sign-in */
  account: 'Account',
  scopes: 'Scopes',
  reaches: 'Reaches',
  accountOn: (account: string, host: string) => `${account} on ${host}`,
  reachesAll: (account: string, owner: string | undefined, host: boolean) =>
    `Every ${host ? 'repository' : 'project'} ${account} can${owner === undefined ? '' : `, ${owner}’s included`}`,
  useIt: 'Use this sign-in',

  /* a server */
  ownService: (service: string) => `Your company’s ${service}`,
  projectsService: (project: string, service: string) => `${project}’s ${service}`,
  address: 'Server address',
  siteTitle: 'Your Jira site',
  siteAddress: 'Site address',
  sitePlaceholder: 'https://your-site.atlassian.net',
  addressPlaceholder: 'https://git.example.com',
  asking: (host: string) => `Asking ${host}`,
  answers: (product: string, host: string) => `${product} answers at ${host}`,
  fromRemote: (project: string, remote: string) => ` · from ${project}’s remote, ${remote}`,
  notAnAddress: 'That isn’t a server’s address',
  nothingAt: (host: string) => `Nothing answers at ${host}`,
  notService: (host: string, service: string) => `${host} isn’t a ${service} server`,
  notSite: (host: string) => `${host} isn’t a Jira site`,
  instead: (host: string) => `${host} instead`,
  continue: 'Continue',

  /* a token */
  makeOn: (where: string) => `Make a token on ${where}`,
  makeAtlassian: 'Make an Atlassian API token',
  makeNewAtlassian: 'Make a new API token',
  makeLinear: 'Make a key in Linear',
  makeClickUp: 'Make a token in ClickUp',
  open: (where: string) => `Open ${where}’s token page`,
  openAtlassian: 'Open Atlassian’s API tokens',
  openLinear: 'Open Linear’s settings',
  openClickUp: 'Open ClickUp’s Apps settings',
  openAccessTokens: (host: string) => `Open ${host}’s access tokens`,
  githubFilled: (owner: string | undefined) => (owner === undefined ? 'Opens filled in.' : `Opens filled in, for ${owner}.`),
  classicFilled: 'Opens with the repo and workflow scopes ticked.',
  gitlabFilled: 'Opens with the api scope ticked.',
  /** `pick` draws the step that picks the repositories, with their list under it past two. */
  githubSteps: <T>(repositories: ReadonlyArray<string> | null, pick: (line: string) => T) => [
    repositories === null
      ? 'Under Repository access, choose the repositories Althar works in.'
      : pick(`Under Repository access, choose Only select repositories: ${these(repositories)}.`),
    'Generate token, then copy it.',
  ],
  classicSteps: ['Set when it runs out.', 'Generate token, then copy it.'],
  gitlabSteps: ['Set when it runs out.', 'Create token, then copy it.'],
  /** A company's own GitLab, which may sign in through its single sign-on: that comes first, then the token page. */
  gitlabServerSteps: (host: string) => [
    `Sign in to ${host} if it asks, with your company’s single sign-on where it uses one.`,
    'Set when it runs out.',
    'Create token, then copy it.',
  ],
  bitbucketSteps: [
    'Create API token with scopes.',
    'Name it Althar, and set when it runs out.',
    'Choose Bitbucket as the app, then tick the scopes below.',
    'Create, then copy the token.',
  ],
  bitbucketServerSteps: ['Create token, named Althar.', 'Give it Project read and Repository write.', 'Create, then copy it.'],
  jiraSteps: ['Create API token.', 'Name it Althar, and set when it runs out: a year at most.', 'Create, then copy it.'],
  jiraServerSteps: ['Create token, named Althar.', 'Set when it runs out.', 'Create, then copy it.'],
  linearSteps: ['Under Personal API keys, New key: name it Althar.', 'Create, then copy it.'],
  clickupSteps: ['Under API Token, Generate.', 'Copy the token, which starts pk_.'],
  /** A fine-grained GitHub token's permissions, by GitHub's names for them, and why each. */
  githubPermissions: [
    { name: 'Contents', level: 'Read and write', why: 'push a task’s branch' },
    { name: 'Pull requests', level: 'Read and write', why: 'open, update and merge them' },
    { name: 'Commit statuses', level: 'Read', why: 'see them pass or fail' },
    { name: 'Actions', level: 'Read', why: 'read a failed job’s log' },
    { name: 'Issues', level: 'Read and write', why: 'read and comment' },
    { name: 'Workflows', level: 'Read and write', why: 'push changes to its workflows' },
  ],
  /** Why a Bitbucket token needs a scope, where it says. */
  bitbucketWhy: {
    who: 'who you are',
    write: 'who can write',
    push: 'push a task’s branch',
    pullRequests: 'open, update and merge',
    pipelines: 'build statuses and logs',
  },
  scopesToTick: 'The scopes to tick',
  waitingClipboard: 'Waiting for a token on the clipboard',
  pasteMyself: 'Paste it myself',
  pasteIt: 'Paste it',

  /* Trello */
  trelloKeyTitle: 'Make a Power-Up key on Trello',
  openPowerUps: 'Open Trello’s Power-Up admin',
  trelloKeySteps: [
    'New: name it Althar, choose your Workspace, Create.',
    'API key › Generate a new API key.',
    'Copy the API key, not the secret beside it.',
  ],
  keyField: 'Power-Up API key',
  keyPlaceholder: '32 characters',
  allowTitle: 'Allow Althar on Trello',
  openAllow: 'Open Trello’s allow page',
  madeForKey: (last: string) => `Made for your key ····${last}: Althar, read and write, no expiry.`,
  allowSteps: ['Allow.', 'Trello shows a token. Copy it.'],

  /* pasting */
  pasteToken: 'Paste the token',
  pasteNewToken: 'Paste the new token',
  pasteKey: 'Paste the key',
  pasteTrello: 'Paste the token Trello showed',
  email: 'Your Atlassian account’s email',
  emailFrom: (project: string | null) => (project === null ? 'From your git config' : `From ${project}’s git config`),
  orPaste: 'Or paste it',
  check: 'Check',
  keptToken: (where: string) => `Kept encrypted on ${where}.`,
  looksLike: (service: string, product: string) =>
    product === 'bitbucket_cloud' || product === 'jira_cloud'
      ? 'An Atlassian token'
      : product === 'linear'
        ? 'A Linear key'
        : product === 'clickup'
          ? 'A ClickUp token'
          : `A ${service} token`,

  /* what it can do */
  canDo: (service: string) => `What ${service} lets Althar do`,
  checking: 'Checking what it can do',
  asked: (service: string, owner: string | undefined) =>
    `Asking ${service} what this sign-in can do${owner === undefined ? '' : ` in ${owner}`}.`,
  connectedAs: (login: string) => `Connected as ${login}`,
  connectedTo: (workspace: string) => `Connected to ${workspace}`,
  isBack: (service: string) => `${service} is back`,
  didntTake: (service: string) => `${service} didn’t take that token`,
  didntWork: 'That token didn’t work',
  didntAnswer: (service: string) => `${service} didn’t answer`,
  cantPush: 'This token can’t push',
  roleCantPush: 'Your account can’t push there',
  /** Where the service says which repositories the account may only read. */
  cantPushTo: (names: ReadonlyArray<string>) =>
    names.length === 1 ? `You can’t push to ${list(names)}` : `You can’t push to ${number(names.length)} of these repositories`,
  cantOpen: (product: string) => `This token can’t open ${changes(product)}`,
  cantReadRuns: 'This token can’t read check runs',
  cantReadChecks: 'This token can’t read checks',
  cantReadIssues: 'This token can’t read issues',
  cantChangeIssues: 'This token can’t change issues',
  roleCantChange: 'Your account can’t change issues there',
  cantSee: 'It doesn’t reach every repository',
  restrictedTitle: (owner: string) => `${owner} keeps gh’s sign-in out`,
  ssoTitle: (owner: string) => `${owner} wants this token authorized`,
  notEverything: 'It can’t do everything Althar needs',

  needs: {
    server: 'The server',
    site: 'Site',
    key: 'A Power-Up API key',
    reach: (repositories: ReadonlyArray<string>) => `Reaches ${named(repositories)}`,
    reachAll: 'Reaches the projects’ repositories',
    push: 'Push a task’s branch',
    changes: (product: string) => `Open, update and merge ${changes(product)}`,
    checks: (product: string) =>
      product === 'gitlab'
        ? 'Read pipelines and job logs'
        : product === 'bitbucket_cloud' || product === 'bitbucket_dc'
          ? 'Read build statuses and pipeline logs'
          : 'Read checks and a failed job’s log',
    issues: 'Read issues and comment on them',
    read: (product: string) =>
      product === 'trello'
        ? 'Reads your boards'
        : product === 'linear'
          ? 'Reads your workspace’s issues'
          : product === 'clickup'
            ? 'Reads your workspaces’ tasks'
            : 'Reads its issues',
    comment: (product: string) =>
      product === 'trello' ? 'Comments on cards' : product === 'clickup' ? 'Comments on tasks' : 'Comments on issues',
    move: (product: string) =>
      product === 'trello'
        ? 'Moves cards between lists'
        : product === 'linear'
          ? 'Moves an issue’s status'
          : product === 'clickup'
            ? 'Moves a task’s status'
            : 'Moves them through their workflow',
    account: (product: string, service: string, hosted: boolean) =>
      product === 'bitbucket_cloud' || product === 'jira_cloud'
        ? 'Your Atlassian account'
        : hosted
          ? `Your ${service} account`
          : 'Your account there',
  },
  /** A Bitbucket reach's level, as its API names it. */
  levels: { read: 'Read', write: 'Write', admin: 'Admin' },
  counted: (product: string, count: number) =>
    product === 'trello'
      ? plural(count, { one: '1 board', other: `${number(count)} boards` })
      : product === 'linear'
        ? plural(count, { one: '1 team', other: `${number(count)} teams` })
        : product === 'clickup'
          ? plural(count, { one: '1 workspace', other: `${number(count)} workspaces` })
          : plural(count, { one: '1 project', other: `${number(count)} projects` }),
  why: {
    refused: (service: string) => `${service} didn’t take this token: it may be mistyped, revoked or run out.`,
    scope: (scope: string) => `The token wasn’t given the ${scope} scope.`,
    permission: (permission: string) => `${permission} isn’t allowed on this token.`,
    role: (role: string | null) => (role === null ? 'Your account can’t do this there.' : `As ${role}, your account can’t do this there.`),
    /** Repositories the account may only read: someone else's, as a project cloned from another's repository is. */
    readOnly: (names: ReadonlyArray<string>) =>
      names.length === 1
        ? `It’s ${ownersOf(names)}’s repository, and your account can only read it.`
        : `Your account can only read ${ownersOf(names)}’s repositories.`,
    unseen: (names: ReadonlyArray<string>) => `It doesn’t see ${named(names)}.`,
    noPush: (names: ReadonlyArray<string>) => `It can read ${named(names)} but not push there.`,
    notInstalled: (owner: string) => `Althar isn’t installed on ${owner} yet.`,
    restricted: (owner: string) => `${owner} keeps out apps that sign in with OAuth, gh among them, until its owners approve one.`,
    sso: (owner: string) => `${owner} signs in with SAML: the token needs authorizing for it.`,
    noCheckRuns: 'Fine-grained tokens can’t read check runs.',
    unreadable: (service: string) => `${service} doesn’t say what this token may change.`,
  },
  fix: {
    /** Sets a GitHub token's permission: to read only, or to read and write. */
    githubSet: (permission: string, readOnly: boolean) => `Set ${permission} to ${readOnly ? 'Read' : 'Read and write'}, then Update.`,
    githubAdd: (names: ReadonlyArray<string>) => `Add ${these(names)} under Repository access, then Update.`,
    githubPush: (names: ReadonlyArray<string>, owner: string) =>
      `Give it Contents: Read and write on ${these(names)}, with ${owner} as its resource owner, then Update.`,
    push: (service: string) => `Give the token write access there on ${service}, or connect with one that has it.`,
    appPush: (owner: string) => `Let Althar’s app write to these on ${owner}: its owners approve that in its settings there.`,
    githubScope: (scope: string) => `Tick ${scope}, then Update token.`,
    remake: (service: string, scope: string) => `A ${service} token keeps the scopes it was made with: make one with ${scope}.`,
    restricted: (owner: string) => `Its owners can approve GitHub CLI for ${owner}, or you can make a token instead.`,
    sso: (owner: string) => `Authorize the token for ${owner} on GitHub, then check again.`,
    classic: 'A classic token reads them.',
    role: 'Its owners can give your account write access there.',
    /** For repositories the account may only read: work on a fork of your own, or ask for access; or only read. */
    readOnly: (names: ReadonlyArray<string>) =>
      `Fork ${names.length === 1 ? 'it' : 'them'} to work on your own copy, or ask ${ownersOf(names)} for write access. Connected as it is, Althar only reads ${names.length === 1 ? 'it' : 'them'}.`,
    fork: 'Fork it on GitHub',
    changeOn: (service: string) => `Change it on ${service}`,
    checkAgain: 'Check again',
    asItIs: 'Connect as it is',
    makeNew: 'Make a new one',
    pasteAnother: 'Paste another',
    tokenInstead: 'Make a token instead',
    authorize: (owner: string) => `Authorize it for ${owner}`,
    classicToken: 'Make a classic token',
  },
  expires: {
    renews: (service: string) => `Through Althar’s ${service} app; renews itself.`,
    cli: (tool: string) => `${tool}’s token; it runs out when ${tool}’s does.`,
    on: (date: string) => `The token runs out on ${date}.`,
    never: 'The token doesn’t run out.',
  },
  done: 'Done',
}

/** What the walk's view model says itself, where nothing was given (useConnect). */
const walk = {
  emptyToken: 'Paste the token first',
  emptyEmail: 'Type the email your Atlassian account signs in with',
  emptyKey: 'Paste the Power-Up’s API key first',
}

/** The code hosts and trackers, as a list (ConnectionsView). */
const connectionsView = {
  label: 'Code hosts and trackers',
  /** Side by side, as a dialog shows them: what each kind is for. */
  columns: {
    hosts: { title: 'Code hosts', note: 'Pull requests, their checks and review comments' },
    trackers: { title: 'Trackers', note: 'Issues become tasks, and tasks move their issues' },
  },
  what: { host: 'Pull requests', tracker: 'Issues' },
  /** Where a project's code is, on a service not connected. */
  here: (project: string) => `${project}’s code is here`,
  on: (project: string, host: string) => `${project}’s code is on ${host}`,
  reading: 'Reading the connections',
  backToList: 'Back to code hosts and trackers',
  /** Back from a walk in, to one kind's list. */
  backTo: { hosts: 'Back to code hosts', trackers: 'Back to trackers' },
}

/** Connecting in a dialog (ConnectDialog). */
const connectDialog = { done: 'Done', backToList: 'Back to code hosts and trackers' }

/** Settings › Code hosts and trackers (CodeHostsSection). */
const codeHosts = {
  kinds: {
    hosts: {
      title: 'Code hosts',
      note: 'Where your projects’ code is. Connected, Althar opens pull requests there and follows their checks and review comments.',
      offered: 'Code hosts to connect',
    },
    trackers: {
      title: 'Trackers',
      note: 'Where your issues are. Connected, an issue can become a task, and a task’s issue moves along with it.',
      offered: 'Trackers to connect',
    },
  },
  connected: (login: string) => `Connected as ${login}`,
  signedOut: (login: string) => `Signed out as ${login}`,
  connect: 'Connect',
  /** Over the services to connect, after those connected. */
  another: 'Connect another',
  /** Connect's name for a screen reader, saying which it connects. */
  connectOne: (service: string) => `Connect ${service}`,
  signInAgain: 'Sign in again',
  signInAgainTo: (which: string) => `Sign in again to ${which}`,
  disconnect: 'Disconnect',
  disconnectOne: (which: string) => `Disconnect ${which}`,
  add: { server: 'Add a server…', workspace: 'Add a workspace…', either: 'Add…' },
  /** In the menu, where more than one service takes another. */
  addOne: { server: (service: string) => `A ${service} server`, workspace: (service: string) => `A ${service} workspace` },
  addLabel: { server: 'Add a server', workspace: 'Add a workspace', either: 'Add a server or a workspace' },
  back: 'Back to code hosts and trackers',
  /** A connection's name, where it isn't the hosted service: the service, and its workspace or server. */
  named: (service: string, where: string) => `${service} · ${where}`,
}

export const connect = { connectFlow, walk, connectionsView, connectDialog, codeHosts }
