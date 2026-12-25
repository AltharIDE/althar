/* ProjectRules: a project’s rules, as its charter. */

import { formats } from '../../../formats'

const { number, plural } = formats('en-GB')

/** A choice, as its menu offers it. */
interface Choice {
  title: string
  /** What choosing it means, in a line. */
  note: string
}

/** A value of a setting, as its menu offers it and as the sentence says it. */
interface Worded extends Choice {
  word: string
}

/** A kind of request, in the words each sentence needs. */
interface KindWords {
  /** Its name, as its menu is headed. */
  name: string
  /** After "never": force push. */
  does: string
  /** After "before", "with" or "like": force pushing. */
  doing: string
  /** Commands it catches, as examples. */
  catches: readonly string[]
  /** What it never catches, after the examples. */
  except?: string
}

type Kind = 'default-branch' | 'force-push' | 'many-branches' | 'delete-branch' | 'deploy' | 'outside' | 'speak'

/** Where a command rule can sit. */
type Place = 'never' | 'ask' | 'allow'

type SandboxList = 'commands' | 'hosts'

/** What asks: each kind of what can’t be undone, asking or never allowed. */
interface WhatAsksText {
  title: string
  lede: string
  kinds: Record<'history' | 'publish' | 'speak' | 'secrets', { name: string; catches: readonly string[] }>
  /** Where each kind can sit, as its word and its menu say. */
  place: Record<'asks' | 'never', Choice>
  /** What secrets are: refused, whatever the project says. */
  secrets: string
  yours: string
  askMore: string
}

/** `keychain` is what this computer keeps sign-ins in (the kit’s devices). */
export const whatAsks = (keychain: string): WhatAsksText => ({
  title: 'What asks',
  lede: 'Agents go ahead with everything else, in every task.',
  kinds: {
    history: {
      name: 'Lost work and history',
      catches: [
        'git push --force',
        'a push to main',
        'deleting another branch',
        'discarding changes in another checkout',
        'deleting outside the task',
      ],
    },
    publish: { name: 'Publishing and merging', catches: ['a merge', 'npm publish', 'a release or its tag', 'terraform destroy'] },
    speak: { name: 'Speaking for you', catches: ['a post on someone else’s pull request or issue', 'a message through an MCP server'] },
    secrets: { name: 'Secrets', catches: ['~/.ssh', 'token files', `the ${keychain}`] },
  },
  place: {
    asks: { title: 'Asks you', note: 'Every time' },
    never: { title: 'Never', note: 'Refused outright' },
  },
  secrets: 'Never',
  yours: 'Your own',
  askMore: 'Ask about more',
})

/** ProjectRules and ProjectTaskRules: a project’s rules, read as sentences. `thisDevice` is what this computer is called. */
interface ProjectRulesText {
  title: string
  lede: (project: string) => string
  /** Each sentence's word in the margin. */
  label: {
    always: string
    never: string
    ask: string
    allow: string
    rest: string
    sandbox: string
    tally: string
    finished: string
    limits: string
  }
  /** What no project can change. */
  fixed: string
  /** Who the sentences are about: first named, then again. */
  agents: string
  they: string
  /** How lists end: a, b and c; a, b or c. */
  and: string
  or: string
  kinds: Record<Kind, KindWords>
  catches: string
  /** The menu a kind's word opens: where it can sit. */
  place: Record<Place | 'rest', Choice>
  /** What sitting with the rest means, by what the rest gets. */
  withTheRest: (mode: string) => string
  never: { does: (subject: string) => string; andRuns: string; runs: (subject: string) => string; none: string }
  ask: { before: (subject: string) => string; andRunning: string; running: (subject: string) => string; none: string }
  allow: { with: (subject: string) => string; none: string }
  /** Under what always asks, what goes ahead and the rest while everything is allowed. */
  off: string
  /** The switch over the sentences: its name, and what it does. */
  allowAll: { title: string; note: (project: string) => string }
  /** The + at a sentence's end. */
  add: Record<Place, string>
  /** The field a command is typed in. */
  field: string
  /** Enter on an empty field. */
  typeFirst: string
  rest: {
    like: string
    alone: string
    colon: string
    label: string
    mode: Record<'rules' | 'coordinator' | 'ask', Worded & { after: string }>
  }
  /** What leads' sandboxes let through from the start, in two sentences, and what still holds. */
  sandbox: {
    runs: string
    outside: string
    anyWay: string
    noCommands: string
    reach: string
    withoutAsking: string
    /** After the hosts, while the rest isn't allowed: they ask until it is. */
    once: string
    noHosts: string
    holds: string
    add: Record<SandboxList, string>
    field: Record<SandboxList, string>
    /** Under the field, before anything is typed, and once something is. */
    empty: Record<SandboxList, string>
    typed: Record<SandboxList, string>
    /** A command as typed, after what it will do. */
    typedBefore: <T>(said: string, command: T) => Array<T | string>
  }
  /** How each kind went lately, a line each: its name, then how often it asked and was allowed, was refused and worked around. */
  tally: {
    names: Record<'unclear' | 'command' | 'credentials' | 'code-host' | 'reader' | 'other', string>
    asked: (times: number, allowed: number) => string
    refused: (times: number, around: number) => string
    none: string
    /** A kind’s line: its name, then what was asked and refused of it. */
    line: (name: string, said: readonly string[]) => string
  }
  finished: {
    opens: string
    pushes: string
    /** The clause's start where its work stays on this computer. */
    keeps: string
    onBranch: string
    named: string
    titled: string
    prTitled: string
    described: string
    label: string
    note: string
    end: Record<'draft' | 'ready' | 'none' | 'here', Worded>
  }
  branches: { label: string; note: string; each: string }
  titles: { label: string; note: string; each: string }
  templates: { label: string; note: string; every: string; some: string; none: string }
  /** What a limit does; `after` goes on from the word, where the sentence needs it. */
  limits: { when: string; rotating: string; label: string; limit: Record<'move' | 'wait' | 'ask', Worded & { after?: string }> }
  accounts: {
    works: (agent: string) => string
    /** Between an agent's accounts, in the order work goes through them. */
    andThen: string
    label: (agent: string) => string
    uses: string
    rotation: string
    rotate: { first: Choice; next: Choice }
    note: string
  }
  /** Between the things in a list, before the last two. */
  comma: string
  /** `and` or `or` between a list’s last two things. */
  spaced: (word: string) => string
  /** What a sentence ends with. */
  stop: string
  /** After what a kind catches, what it never does. */
  excepted: (except: string) => string
}

export const projectRules = (thisDevice: string): ProjectRulesText => ({
  title: 'Rules',
  lede: (project) => `For every task in ${project}, from its next request on`,
  label: {
    always: 'Always',
    never: 'Never',
    ask: 'Ask me',
    allow: 'Go ahead',
    rest: 'The rest',
    sandbox: 'Sandbox',
    tally: 'Last 14 days',
    finished: 'Finished',
    limits: 'Limits',
  },
  fixed: 'No agent, in any project, reads your credentials or keys, or reaches the code host except through Althar.',
  agents: 'Agents',
  they: 'They',
  and: 'and',
  or: 'or',
  kinds: {
    'default-branch': {
      name: 'Pushing to the default branch',
      does: 'push to the default branch',
      doing: 'pushing to the default branch',
      catches: ['git push origin main', 'git push origin HEAD:main'],
      except: 'each repository’s own default',
    },
    'force-push': {
      name: 'Force pushes',
      does: 'force push',
      doing: 'force pushing',
      catches: ['git push -f', 'git push --force-with-lease'],
    },
    'many-branches': {
      name: 'Pushing every branch, tags, or a pattern of branches',
      does: 'push several branches or tags',
      doing: 'pushing several branches or tags',
      catches: ['git push --all', 'git push --tags', 'git push origin "feat/*"'],
    },
    'delete-branch': {
      name: 'Deleting branches that aren’t the task’s',
      does: 'delete other branches',
      doing: 'deleting other branches',
      catches: ['git push origin --delete old-spike', 'git push --prune'],
      except: 'never the task’s own branch',
    },
    deploy: {
      name: 'Deploying and publishing',
      does: 'deploy or publish',
      doing: 'deploying or publishing',
      catches: ['fly deploy', 'terraform apply', 'npm publish', 'make deploy'],
    },
    outside: {
      name: 'Writing outside the task’s worktree',
      does: 'write outside the task',
      doing: 'writing outside the task',
      catches: ['cp .env ~/backup', 'git status > ~/.zshrc'],
    },
    speak: {
      name: 'Posting for you',
      does: 'post for you',
      doing: 'posting for you',
      catches: ['a comment on someone else’s pull request', 'a message through an MCP server'],
    },
  },
  catches: 'Catches',
  place: {
    never: { title: 'Never', note: 'Refused outright' },
    ask: { title: 'Always ask me', note: 'Waits for you, whoever would answer' },
    allow: { title: 'Always allowed', note: 'Goes ahead without asking' },
    rest: { title: 'The rest', note: '' },
  },
  withTheRest: (mode) => `With the rest: ${mode}`,
  never: {
    does: (subject) => `${subject} never `,
    andRuns: ', and never run ',
    runs: (subject) => `${subject} never run `,
    none: 'Nothing is refused outright.',
  },
  ask: {
    before: (subject) => `${subject} ask you before `,
    andRunning: ', and before running ',
    running: (subject) => `${subject} ask you before running `,
    none: 'Nothing always waits for you.',
  },
  allow: {
    with: (subject) => `${subject} go ahead with `,
    none: 'Nothing goes ahead by a rule yet.',
  },
  off: 'Off while everything is allowed.',
  allowAll: {
    title: 'Allow everything',
    note: (project) => `Nothing in ${project} waits for you but what can’t be undone. Never still holds.`,
  },
  add: {
    never: 'Add a command to Never',
    ask: 'Add a command to Ask me',
    allow: 'Add a command to Go ahead',
  },
  field: 'A command, as it starts',
  typeFirst: 'Type the command first.',
  rest: {
    like: 'Everything else, like ',
    alone: 'Everything else',
    colon: ': ',
    label: 'Everything else',
    mode: {
      rules: {
        word: 'allowed',
        title: 'Allowed',
        note: 'Goes ahead, unless Althar can’t read it',
        after: 'What Althar can’t read comes to you.',
      },
      coordinator: {
        word: 'the coordinator decides',
        title: 'The coordinator decides',
        note: 'What it can’t settle comes to you',
        after: 'What it can’t settle, and what Althar can’t read, comes to you.',
      },
      ask: {
        word: 'ask me',
        title: 'Ask me',
        note: 'Reads and the task’s own files still go ahead',
        after: 'Reads and the task’s own files still go ahead.',
      },
    },
  },
  sandbox: {
    runs: 'Leads run ',
    outside: ' outside their sandbox from the start',
    /** After the commands, where some are run more than one way: npx vite as vite. */
    anyWay: ', however they’re run',
    noCommands: 'Leads run every command in their sandbox first.',
    reach: ' They reach ',
    withoutAsking: ' without asking',
    once: ', once everything else is allowed',
    noHosts: ' Every host they reach asks first.',
    holds: ' What stays in their sandbox runs without asking; what leaves it meets these rules.',
    add: { commands: 'Add a command leads run outside their sandbox', hosts: 'Add a host leads reach without asking' },
    field: { commands: 'A command, as it starts', hosts: 'A host' },
    empty: {
      commands: 'How the command starts',
      hosts: 'A host such as registry.npmjs.org',
    },
    typed: { commands: 'Runs outside the sandbox', hosts: 'Reached without asking' },
    typedBefore: (said, command) => [said, ' ', command],
  },
  tally: {
    names: {
      unclear: 'Commands Althar couldn’t read',
      command: 'Commands this project names',
      credentials: 'Reading credentials or keys',
      'code-host': 'Changing things on the code host',
      reader: 'What a reader may not do',
      other: 'Everything else',
    },
    asked: (times, allowed) => {
      const asked = `asked you ${plural(times, { one: 'once', other: `${number(times)} times` })}`
      const all = plural(times, { one: 'and you allowed it', other: `and you allowed all ${number(times)}` })
      return `${asked}, ${allowed === times ? all : `and you allowed ${number(allowed)}`}`
    },
    refused: (times, around) => {
      const refused = `refused ${plural(times, { one: 'once', other: `${number(times)} times` })}`
      if (around === 0) return refused
      const every = plural(times, { one: 'that time', other: 'each time' })
      return `${refused}, and agents found another way ${around === times ? every : `${number(around)} times`}`
    },
    none: 'Nothing asked you or was refused.',
    line: (name, said) => `${name}: ${said.join('; ')}.`,
  },
  finished: {
    opens: 'A finished task opens ',
    pushes: 'A finished task pushes ',
    keeps: 'A finished task keeps ',
    onBranch: ', on a branch named ',
    named: ', named ',
    titled: ' and titled ',
    prTitled: '. A pull request opened from it is titled ',
    described: ', described in ',
    label: 'When a task is done',
    note: 'Merging stays yours',
    end: {
      draft: { word: 'a draft pull request', title: 'Open a draft pull request', note: 'Checks run on it; you mark it ready' },
      ready: {
        word: 'a pull request for review',
        title: 'Open a pull request for review',
        note: 'Ready for review as soon as its last step passes',
      },
      none: { word: 'its branch alone', title: 'Push the branch only', note: 'You open the pull request when you want one' },
      here: {
        word: `its work on ${thisDevice}`,
        title: `Keep it on ${thisDevice}`,
        note: 'Nothing is pushed; you push it when you want',
      },
    },
  },
  branches: { label: 'Branch names', note: '{key} is the issue’s key, {slug} the task’s name', each: 'as each repository says' },
  titles: { label: 'Pull request titles', note: '{key} is the issue’s key, {title} the task’s title', each: 'as each repository says' },
  templates: {
    label: 'Descriptions',
    note: 'The repository’s pull request template, where it has one',
    every: 'each repository’s template',
    some: 'each repository’s template, where it has one',
    none: 'Althar’s own words',
  },
  limits: {
    when: 'When an account runs out, the work ',
    rotating: 'When an account runs out, the work goes on with the agent’s next account, then ',
    label: 'When an account runs out',
    limit: {
      move: {
        word: 'moves to the strongest model with usage left',
        title: 'Move to the strongest model with usage left',
        note: 'On any of your plans; with none left, it waits for the reset',
      },
      wait: {
        word: 'waits for the reset',
        title: 'Wait for the reset',
        note: 'Runs again at the reset',
      },
      ask: {
        word: 'waits for you',
        after: ' to move it to a model with usage left, or to wait for the reset',
        title: 'Ask me',
        note: 'Move it to a model with usage left, or wait for the reset',
      },
    },
  },
  accounts: {
    works: (agent) => ` ${agent} works on `,
    andThen: ' or ',
    label: (agent) => `${agent} accounts this project may use`,
    uses: 'Works on',
    rotation: 'Account strategy',
    rotate: {
      first: { title: 'Stay on the first', note: 'Then the work does as the limit says' },
      next: { title: 'Go on with the next', note: 'The agent’s next account here, then as the limit says' },
    },
    note: 'Choose the accounts this project may use and how new conversations pick one',
  },
  comma: ', ',
  spaced: (word) => ` ${word} `,
  stop: '.',
  excepted: (except) => `; ${except}`,
})
