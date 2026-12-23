/* Welcome: the first run. */

import { formats } from '../../../formats'

const { number, plural } = formats('en-GB')

interface WelcomePageText {
  /** Its name on the track. */
  label: string
  title: string
  body: string
}

/** Welcome: the first run’s tour and setup. `on` is what this computer is called, and the chord that makes the project. */
interface WelcomeText {
  name: string
  /** The track, read out. */
  steps: string
  skip: string
  back: string
  next: string
  /** The tour's last page goes on to the setup. */
  setUp: string
  tour: Record<'projects' | 'coordinator' | 'makers' | 'review', WelcomePageText>
  /** Every agent Althar runs, a mark each on the makers' page, read out. */
  makers: string
  agents: {
    label: string
    title: string
    line: string
    /** Over the agents on this computer. */
    here: string
    list: string
    asking: string
    /** None on this computer, with those it could have under it. */
    noneHere: string
    /** None at all: none here, and none offered. */
    noneAtAll: string
    /** Asks the agents again, after their list couldn't be read. */
    retry: string
    go: string
    without: string
  }
  project: {
    label: string
    title: string
    line: string
    over: string
    name: string
    make: string
    makeKbd: string
    /** Make the project, with nothing ticked. */
    nothing: string
  }
  /** What other tools left in the project's folders, brought in: its worktrees, setup and conversations. */
  bring: { label: string; title: string; line: string; notNow: string }
  code: { label: string; title: string; line: string; go: string; notNow: string }
  issues: { label: string; title: string; line: string; open: (project: string) => string; theProject: string }
  /** The live region, as each step arrives. */
  arrived: (n: number, of: number, title: string) => string
}

export const welcome = (on: { this: string; makeKbd: string }): WelcomeText => ({
  name: 'Althar',
  steps: 'Steps',
  skip: 'Skip',
  back: 'Back',
  next: 'Next',
  setUp: 'Set up Althar',
  tour: {
    projects: {
      label: 'Projects',
      title: 'Work happens in projects',
      body: 'One repository or several, with its own coordinator, board, rules and notes. Each task works on its own branch, in a copy of its own, so your folders stay as they are.',
    },
    coordinator: {
      label: 'Coordinator',
      title: 'Meet the coordinator',
      body: 'Tell it what you want done. It plans the work into tasks, gives each an agent to lead it, and brings you only what needs your decision. It writes no code itself.',
    },
    makers: {
      label: 'Makers',
      title: 'Agents from different makers',
      body: 'The agents you already use, each signed in as you, on your own plan. One leads a task, and another maker’s agent reviews its work.',
    },
    review: {
      label: 'Review',
      title: 'Reviewed before you see it',
      body: 'Each change ends in a pull request that carries its review. Merging it stays yours.',
    },
  },
  makers: 'The agents Althar runs',
  agents: {
    label: 'Agents',
    title: 'Your agents',
    line: 'Althar runs the agents you already use, on your own plans. One signed in is enough to start.',
    here: `On ${on.this}`,
    list: `Agents on ${on.this}`,
    asking: 'Asking the agents',
    noneHere: 'None yet: download one below, or install one yourself.',
    noneAtAll: 'None found.',
    retry: 'Check again',
    go: 'Continue',
    without: 'Continue without one',
  },
  project: {
    label: 'Project',
    title: 'Your first project',
    line: 'One repository or several. More can be added later, in its settings.',
    over: 'Let go to add it',
    name: 'Project name',
    make: 'Make the project',
    makeKbd: on.makeKbd,
    nothing: 'Tick a repository, or choose a folder.',
  },
  bring: {
    label: 'Bring in',
    title: 'Already under way',
    line: 'What other tools left in its folders. Nothing there changes.',
    notNow: 'Not now',
  },
  code: {
    label: 'Code',
    title: 'Pull requests',
    line: 'So tasks can open pull requests and read their checks.',
    go: 'Continue',
    notNow: 'Not now',
  },
  issues: {
    label: 'Issues',
    title: 'Issues',
    line: 'Hand the coordinator an issue, and its task links back to it.',
    open: (project) => `Open ${project}`,
    theProject: 'the project',
  },
  arrived: (n, of, title) => `Step ${n} of ${of}: ${title}`,
})

/**
 * The tour’s scenes show one made-up project, Kestrel, and one task in it, 418, followed from what was asked to its
 * review. Read in `Welcome/demo.ts` and `Scenes.tsx`.
 */
export const welcomeDemo = {
  /** Over the coordinator’s thread. */
  coordinator: 'Coordinator',
  /** What every project has of its own. */
  has: { coordinator: 'Its coordinator', board: 'Its board', rules: 'Its rules', notes: 'Its notes' },
  /** What each repository is. */
  roles: { service: 'Service', frontend: 'Frontend', infrastructure: 'Infrastructure' },
  /** The tasks out of the project. */
  tasks: { token: 'Repair token refresh', refunds: 'Rate-limit refunds', keys: 'Backfill idempotency keys' },
  asked: 'You asked',
  said: 'Token refresh breaks when someone’s role changes. Fix it, and keep the old cache.',
  /** The coordinator’s reply. */
  reply:
    'One task. Opus 5 leads it and writes the change; GPT-5.2 reviews it. A security review joins because it touches auth. It starts unless you change it.',
  task: { title: 'Repair token refresh on privilege change', kind: 'Delivery' },
  steps: { implement: 'Implement', review: 'Review', securityReview: 'Security review', verify: 'Verify', settle: 'Settle' },
  /** What the lead is doing, step by step. */
  doing: {
    writing: 'writing the change',
    reading: 'GPT-5.2 reading it',
    securityReview: 'a security review, added by a rule',
    testing: 'running the tests',
  },
  /** How long a step has taken, in its corner. */
  minutes: (n: number) => `${number(n)}m`,
  next: 'next',
  /** What came of a step. */
  findings: (n: number) => plural(n, { one: '1 finding', other: `${number(n)} findings` }),
  settled: (fixed: number, kept: number) => `${number(fixed)} fixed, ${number(kept)} kept`,
  reviewing: 'reading the change',
  claims: {
    cache: 'The old cache is read before the role check, so a demoted session keeps its old scopes until the token expires.',
    rotate: 'Rotate the token on every role change, not only when a role is taken away.',
  },
  setAside: 'Promotions already get a new token at sign-in, and the task asked for demotions only.',
  sealed: 'Reviewed by GPT-5.2 in 2 passes',
  /** When the task was started, and when what was asked was said. */
  justNow: 'just now',
  now: 'now',
  /** How long the review took. */
  took: '3m 10s',
}
