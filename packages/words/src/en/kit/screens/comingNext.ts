/* ComingNext’s folder: the roadmap and its pictures. */

/** ComingNext: the roadmap, for the person to shape. */
interface ComingNextText {
  title: string
  why: string
  stages: Record<'now' | 'next' | 'later', string>
  say: string
  missing: string
  missingLine: string
  suggest: string
  talk: string
}

export const comingNext: ComingNextText = {
  title: 'Shape what’s next',
  why: 'What we’re building, and what comes after. Tell us what you’d need from one before it’s built.',
  stages: { now: 'Being built', next: 'Next', later: 'Later' },
  say: 'Say what you’d need',
  missing: 'What’s missing?',
  missingLine: 'Something you’d want that isn’t here: say what it would do for you.',
  suggest: 'Suggest it on GitHub',
  talk: 'Talk it over on Discord',
}

/** RoadmapPicture: each coming thing drawn as it will work, on Coming next and beside the sign-in. All of it made up. */
export const roadmapPicture = {
  installer: {
    window: 'Althar Setup',
    title: 'Install Althar',
    everyone: 'For everyone on this computer',
    publisher: 'Publisher',
    unknown: 'Unknown publisher',
    verified: 'Althar, verified',
    cancel: 'Cancel',
    install: 'Install',
  },
  trigger: {
    failed: 'Check failed on main',
    rule: 'Fix main when it goes red',
    when: 'When a check fails on main',
    task: 'Fix the failing test',
    running: 'Running',
  },
  phone: {
    now: 'now',
    asks: 'Partial refunds asks',
    run: <T>(command: T): Array<T | string> => ['Run ', command, '?'],
    deny: 'Deny',
    allow: 'Allow',
    allowed: 'Allowed',
    testsRunning: 'tests running on build-01',
  },
  simulator: {
    tried: 'Tried checkout on the simulator.',
    paid: 'Paid',
    screenshot: 'Screenshot · step 3',
    result: 'Paid in two taps; nothing broke.',
    cart: 'Your cart',
    total: 'Total',
    pay: 'Pay',
  },
  /** What a project learned, each with its source. */
  knowledge: {
    queue: { what: 'Refunds go through the queue', from: 'PR #1184’s review' },
    bun: { what: 'Use bun, never npm', from: 'CONTRIBUTING.md' },
    tokens: { what: 'Tokens refresh every 5 minutes', from: 'Task 418' },
  },
  team: {
    refunds: 'Partial refunds',
    webhooks: 'Webhook retries',
    review: 'Review',
    payouts: 'Payout export',
    hosted: 'Hosted',
  },
}
