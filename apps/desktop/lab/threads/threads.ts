import type { ThreadItem } from '@althar/contracts'

type TaskCardContent = Extract<ThreadItem, { kind: 'task' }>['content']
import type { ProjectInk } from '@althar/ui/foundations'

import { card, definition, items } from '../../tests/fixtures'

/*
 * The project's ongoing threads, made up for the lab: althar as a company is
 * built beside its code. Most sit idle; one is at work, one waits on the
 * person, and the oldest rest. Each keeps where it's at (a line its agent
 * rewrites after each turn, as Capy's captains keep NOTES.md and Linear's
 * projects their latest update), what it decided and what's open, what it
 * started (tasks, artifacts, automations), and its conversation.
 */

export const MIN = 60_000
export const HOUR = 60 * MIN
export const DAY = 24 * HOUR
export const NOW = Date.now()
export const ago = (minutes: number) => new Date(NOW - minutes * MIN).toISOString()

/**
 * Where a thread stands, as the app would work it out: its agent at work, a question or a pick that waits on the person, at
 * rest (the usual), or resting: quiet for two weeks or more, folded away until something happens in it.
 */
export type Standing = 'working' | 'yours' | 'idle' | 'resting'

/** What a thread started: a task on the board, an artifact, or an automation that wakes it. */
export interface Made {
  readonly kind: 'task' | 'artifact' | 'automation'
  readonly title: string
  /** As it stands now: "Running", "Merged", "Fridays 9:00". */
  readonly now: string
  /** Under way: a task at work, an automation on. */
  readonly live?: boolean
  /** A task's thread, which opens it. */
  readonly threadId?: string
}

export interface LabThread {
  readonly id: string
  /** Its task's id: a thread is a task on a shelf of its own. */
  readonly taskId: string
  readonly title: string
  /** The captain's area (direction B), in a word. */
  readonly area: string
  readonly ink: ProjectInk
  readonly standing: Standing
  /** Minutes since its last word. */
  readonly last: number
  /** Where it's at: one or two sentences its agent keeps. */
  readonly at: string
  readonly next: string | null
  readonly decided: ReadonlyArray<string>
  readonly open: ReadonlyArray<string>
  /** What waits on the person, where something does. */
  readonly yours: string | null
  /** What it is doing now, where its agent is at work. */
  readonly doing: string | null
  /** When it wakes by itself, where an automation wakes it. */
  readonly wakes: string | null
  readonly made: ReadonlyArray<Made>
  /** Minutes since where it's at was last rewritten. */
  readonly kept: number
  /** What changed in it lately, as a catch-up says it; null where nothing did. */
  readonly news?: string
  /** What it said where it was at before, newest first: minutes ago, and the words. */
  readonly was?: ReadonlyArray<readonly [number, string]>
  readonly items: () => ReadonlyArray<ThreadItem>
}

const said = (text: string, minutes: number): ThreadItem => ({ ...items.you(text), createdAt: ago(minutes) }) as ThreadItem
const says = (text: string, minutes: number): ThreadItem => ({ ...items.says(text, 'claude-code'), createdAt: ago(minutes) }) as ThreadItem
const at = (item: ThreadItem, minutes: number): ThreadItem => ({ ...item, createdAt: ago(minutes) }) as ThreadItem

const taskCard = (slug: string, title: string, phase: TaskCardContent['phase'], minutes: number): TaskCardContent =>
  card({
    taskId: `t_${slug}`,
    threadId: `th_${slug}`,
    title,
    slug,
    phase,
    kind: 'change',
    branch: `althar/${slug}`,
    plan: null,
    change: null,
    step: phase === 'running' ? 'implement' : null,
    lead: 'claude-code',
    startedAt: ago(minutes),
  })

export const THREADS: ReadonlyArray<LabThread> = [
  {
    id: 'th_launch',
    taskId: 't_launch',
    title: 'Launch marketing',
    area: 'Marketing',
    ink: 'clay' as ProjectInk,
    standing: 'yours',
    last: 38,
    kept: 38,
    news: 'Wrote three hero lines for the site, and waits on your pick.',
    was: [
      [
        2 * 24 * 60,
        'The plan is set; a task makes the site’s gallery from the app as it is today. A post of what shipped goes out each Friday.',
      ],
      [6 * 24 * 60, 'A plan for 1.0: Show HN on Tuesday 13 January, then X and Product Hunt; for people running agents by hand.'],
    ],
    at: 'The plan for 1.0 in January is set: Show HN on the 13th, then X and Product Hunt. Three hero lines for the site are ready.',
    next: 'Your pick of the hero line, then the site’s copy follows it.',
    decided: [
      'Launch on Tuesday 13 January, Show HN first',
      'For people running Claude Code or Codex by hand today',
      'No paid ads before 1.0',
    ],
    open: ['A launch video, or the site’s gallery alone?', 'Who else posts on the day'],
    yours: 'Pick the hero line',
    doing: null,
    wakes: 'Fridays at 9:00',
    made: [
      { kind: 'task', title: 'Landing page: a gallery of the app', now: 'Running', live: true, threadId: 'th_landing-gallery' },
      { kind: 'artifact', title: 'Launch plan', now: 'Updated today' },
      { kind: 'automation', title: 'What shipped this week, as a post', now: 'Fridays 9:00', live: true },
    ],
    items: () => [
      said('Let’s plan the marketing for 1.0 in January. Who it’s for, where we post, what we say.', 6 * 24 * 60),
      says(
        'Here’s where I’d start.\n\n**Who it’s for:** people already running Claude Code or Codex by hand, one terminal per task, who lose track once there are three.\n\n**Where:** Show HN first (Tuesday 13 January, 8am Pacific), then X and Product Hunt the same day.\n\n**What we say:** the board, not the agent. Every agent can write code; Althar is where you see all of it.\n\nI put the whole plan in an artifact, **Launch plan**, and I’ll keep it as we go.',
        6 * 24 * 60 - 3,
      ),
      said('Good. The site’s gallery needs to show the real app before then.', 2 * 24 * 60),
      says('Started a task for it, with the screenshots from the app as it is today.', 2 * 24 * 60 - 1),
      at(items.card(taskCard('landing-gallery', 'Landing page: a gallery of the app', 'running', 2 * 24 * 60)), 2 * 24 * 60 - 1),
      said('And every Friday, write up what shipped as a short post I can edit.', 2 * 24 * 60 - 10),
      at(
        items.automation({
          automationId: 'auto_shipped',
          state: 'on',
          definition: definition({
            name: 'What shipped this week',
            prompt: 'Write what merged this week as a short post, in the launch plan’s voice.',
            schedule: { every: 'week', days: [5], at: '09:00' },
            work: { kind: 'task', review: null, end: null },
          }),
        }),
        2 * 24 * 60 - 11,
      ),
      said('Now the hero line for the site.', 41),
      says(
        'Three, each with the line under it:\n\n1. **All your agents, one board.** Claude Code, Codex and the rest, each on its own branch, where you can see them.\n2. **Stop babysitting terminals.** Hand work off, see it come back reviewed.\n3. **The board for agent work.** Plan, run, review and merge, in one window.\n\nI’d go with the first: it says what Althar is before what it fixes.',
        38,
      ),
      at(
        items.question({
          attentionId: 'q_hero',
          message: 'Which hero line?',
          fields: [
            {
              id: 'hero',
              question: 'Which hero line goes on the site?',
              type: 'choice',
              options: [
                { value: '1', label: 'All your agents, one board.', note: 'what I’d pick' },
                { value: '2', label: 'Stop babysitting terminals.' },
                { value: '3', label: 'The board for agent work.' },
              ],
              multiple: false,
              wordsField: 'hero_custom',
              required: false,
            },
          ],
        }),
        38,
      ),
    ],
  },
  {
    id: 'th_hiring',
    taskId: 't_hiring',
    title: 'Hiring a product designer',
    area: 'Hiring',
    ink: 'teal' as ProjectInk,
    standing: 'working',
    last: 3,
    kept: 26 * 60,
    news: '18 more applied since Tuesday; it’s reading their portfolios now.',
    was: [
      [5 * 24 * 60, '23 applied; the take-home brief is next.'],
      [9 * 24 * 60, 'Posted on three boards: one designer, contract to hire.'],
    ],
    at: '41 applied; 9 on the shortlist. The take-home brief is drafted.',
    next: 'Read the last 14 portfolios, then send you the shortlist.',
    decided: ['One designer, contract to hire', 'A paid take-home, half a day'],
    open: ['Remote anywhere, or Europe only?'],
    yours: null,
    doing: 'Reading portfolios: 27 of 41',
    wakes: null,
    made: [{ kind: 'artifact', title: 'Take-home brief', now: 'Draft' }],
    items: () => [
      said('We need a product designer. Help me find one: where to post, what to ask, and read what comes in.', 9 * 24 * 60),
      says('Posted to the three boards we agreed. I’ll read what comes in each morning and keep a shortlist.', 9 * 24 * 60 - 4),
      said('41 now. Go through them and give me your best ten, with why.', 5),
      says('Reading them now: portfolios first, then the notes they sent.', 3),
    ],
  },
  {
    id: 'th_community',
    taskId: 't_community',
    title: 'What people say',
    area: 'Community',
    ink: 'olive' as ProjectInk,
    standing: 'idle',
    last: 6 * 60,
    kept: 6 * 60,
    news: 'Three more ask for Linux; an SSH bug went in as an issue.',
    at: 'This week: three ask for Linux, two for a team plan, one bug with SSH workers (filed).',
    next: 'Tomorrow at 8:00, the next morning’s read.',
    decided: ['Read Discord and GitHub issues each morning', 'Bugs become issues; wishes stay here'],
    open: [],
    yours: null,
    doing: null,
    wakes: 'every day at 8:00',
    made: [{ kind: 'automation', title: 'Morning read of Discord and issues', now: 'Every day 8:00', live: true }],
    items: () => [
      said('Each morning, read the Discord and the GitHub issues, and tell me what people are asking for.', 20 * 24 * 60),
      says('I will, at 8:00 each day. Bugs I’ll file; what people wish for I’ll keep here, counted.', 20 * 24 * 60 - 2),
      says(
        '**This morning:** 4 new in Discord, 2 issues.\n\n- Linux: three more asking (11 in all)\n- A team plan: two\n- SSH workers drop after sleep: filed as an issue\n\nNothing needs you.',
        6 * 60,
      ),
    ],
  },
  {
    id: 'th_brand',
    taskId: 't_brand',
    title: 'Brand and the icon',
    area: 'Brand',
    ink: 'plum' as ProjectInk,
    standing: 'idle',
    last: 6 * 24 * 60,
    kept: 6 * 24 * 60,
    was: [[14 * 24 * 60, 'Four directions for a Christmas icon, in an artifact.']],
    at: 'The Christmas icon ships with 0.14. The app icon stays as it is until after the launch.',
    next: null,
    decided: ['Christmas icon: direction 2, snow on the mark', 'The wordmark stays'],
    open: ['A new app icon for 1.0?'],
    yours: null,
    doing: null,
    wakes: null,
    made: [
      { kind: 'artifact', title: 'Christmas icon directions', now: 'Picked' },
      { kind: 'task', title: 'Christmas icon in the Dock', now: 'Merged', threadId: 'th_christmas-icon' },
    ],
    items: () => [
      said('A Christmas icon for December? Something small.', 14 * 24 * 60),
      says(
        'Four directions in an artifact, **Christmas icon directions**. The second keeps the mark and lays snow on it.',
        14 * 24 * 60 - 20,
      ),
      said('The second. Ship it in the next release.', 6 * 24 * 60),
      at(items.card(taskCard('christmas-icon', 'Christmas icon in the Dock', 'settled', 6 * 24 * 60)), 6 * 24 * 60 - 1),
    ],
  },
  {
    id: 'th_pricing',
    taskId: 't_pricing',
    title: 'Plans and prices',
    area: 'Pricing',
    ink: 'ochre' as ProjectInk,
    standing: 'idle',
    last: 12 * 24 * 60,
    kept: 12 * 24 * 60,
    at: 'Two plans sketched: Solo free, Team €18 a seat. Workers aren’t seats.',
    next: 'Talk to three teams before settling the price.',
    decided: ['Solo stays free', 'Pay per seat, not per agent'],
    open: ['Does a worker count as a seat?', 'A yearly price?'],
    yours: null,
    doing: null,
    wakes: null,
    made: [{ kind: 'artifact', title: 'Plans and prices', now: 'Draft' }],
    items: () => [
      said('How should we price this? Think about who pays.', 13 * 24 * 60),
      says(
        'Two plans to start:\n\n- **Solo**, free: everything on your own computer\n- **Team**, €18 a seat a month: shared projects, workers, reviews across people\n\nWorkers aren’t seats: they’re yours already.',
        12 * 24 * 60,
      ),
    ],
  },
  {
    id: 'th_company',
    taskId: 't_company',
    title: 'Company admin',
    area: 'Company',
    ink: 'slate' as ProjectInk,
    standing: 'resting',
    last: 18 * 24 * 60,
    kept: 18 * 24 * 60,
    at: 'VAT registration filed on 2 December; HMRC answers in about 30 days.',
    next: 'When HMRC writes back: the VAT number into the invoices.',
    decided: ['A limited company in the UK', 'Quarterly VAT'],
    open: [],
    yours: null,
    doing: null,
    wakes: 'on the 1st of the month',
    made: [{ kind: 'automation', title: 'Remind me what’s due this month', now: '1st of the month', live: true }],
    items: () => [said('Help me keep on top of the company’s admin.', 30 * 24 * 60), says('VAT registration is filed.', 18 * 24 * 60)],
  },
  {
    id: 'th_investors',
    taskId: 't_investors',
    title: 'Investor updates',
    area: 'Investors',
    ink: 'indigo' as ProjectInk,
    standing: 'resting',
    last: 17 * 24 * 60,
    kept: 17 * 24 * 60,
    at: 'November’s update went out on 2 December. December’s is due on 5 January.',
    next: 'Draft December’s from what merged and the launch plan.',
    decided: ['Monthly, short, the same four headings'],
    open: [],
    yours: null,
    doing: null,
    wakes: 'on 2 January',
    made: [{ kind: 'automation', title: 'Draft the monthly update', now: '2nd of the month', live: true }],
    items: () => [said('Draft this month’s investor update.', 18 * 24 * 60), says('Drafted and sent for your edit.', 17 * 24 * 60)],
  },
  {
    id: 'th_mobile',
    taskId: 't_mobile',
    title: 'What the phone app is for',
    area: 'Mobile',
    ink: 'moss' as ProjectInk,
    standing: 'resting',
    last: 22 * 24 * 60,
    kept: 22 * 24 * 60,
    at: 'Decided: the phone is a companion (answer, approve, merge), never a second place to work.',
    next: null,
    decided: ['A companion, not a client', 'Answers and merges, no composer for new work'],
    open: [],
    yours: null,
    doing: null,
    wakes: null,
    made: [],
    items: () => [said('What should the phone app be for?', 25 * 24 * 60), says('A companion: answer, approve, merge.', 22 * 24 * 60)],
  },
]

/** A crowd: a project a year in, with a thread for most things. */
const MORE: ReadonlyArray<[string, string, Standing, number, string]> = [
  ['Docs site', 'Docs', 'idle', 2 * 24 * 60, 'The quick start is rewritten; the guides wait for 1.0’s screens.'],
  ['Conference talks', 'Talks', 'idle', 4 * 24 * 60, 'Two talks submitted for March; one accepted.'],
  ['Partnerships', 'Partners', 'idle', 9 * 24 * 60, 'A call with Linear’s team next week about the tracker.'],
  ['Security review', 'Security', 'idle', 11 * 24 * 60, 'The audit’s first report is in; two findings to fix.'],
  ['Newsletter', 'Newsletter', 'resting', 16 * 24 * 60, '312 subscribers; the next goes out with the launch.'],
  ['Office and equipment', 'Office', 'resting', 30 * 24 * 60, 'The second monitor is ordered.'],
  ['Open source licence', 'Licence', 'resting', 40 * 24 * 60, 'Decided: Apache 2.0 for the kit, the app stays closed.'],
  ['Accounting', 'Accounts', 'resting', 45 * 24 * 60, 'The accountant has the year’s receipts.'],
  ['Customer calls', 'Customers', 'idle', 3 * 24 * 60, 'Five calls this month; notes in the artifact.'],
  ['Competitors', 'Market', 'idle', 7 * 24 * 60, 'T3 Code ships an inbox sidebar; Capy dropped Build mode.'],
]

const INKS = ['sand', 'rose', 'brick', 'umber', 'teal', 'clay', 'olive', 'plum', 'indigo', 'ochre'] as const

export const CROWD: ReadonlyArray<LabThread> = [
  ...THREADS,
  ...MORE.map(([title, area, standing, last, where], i): LabThread => {
    const slug = title.toLowerCase().replace(/[^a-z]+/g, '-')
    return {
      id: `th_${slug}`,
      taskId: `t_${slug}`,
      title,
      area,
      ink: INKS[i % INKS.length] as ProjectInk,
      standing,
      last,
      kept: last,
      at: where,
      next: null,
      decided: [],
      open: [],
      yours: null,
      doing: null,
      wakes: null,
      made: [],
      items: () => [said(`Let’s keep ${title.toLowerCase()} here.`, last + 60), says(where, last)],
    }
  }),
]

/** The order a list shows them in: what waits on the person, what's at work, then the rest by their last word. */
const RANK: Record<Standing, number> = { yours: 0, working: 1, idle: 2, resting: 3 }
export const ordered = (all: ReadonlyArray<LabThread>) => [...all].sort((a, b) => RANK[a.standing] - RANK[b.standing] || a.last - b.last)

/** A last word's age, as a list says it: "3m", "6h", "12d". */
export const ageOf = (minutes: number): string =>
  minutes < 60
    ? `${Math.max(1, Math.round(minutes))}m`
    : minutes < 24 * 60
      ? `${Math.round(minutes / 60)}h`
      : `${Math.round(minutes / (24 * 60))}d`

/** A last word's age, said: "3 minutes ago", "yesterday", "12 days ago". */
export const agoOf = (minutes: number): string => {
  if (minutes < 2) return 'just now'
  if (minutes < 60) return `${Math.round(minutes)} minutes ago`
  if (minutes < 90) return 'an hour ago'
  if (minutes < 24 * 60) return `${Math.round(minutes / 60)} hours ago`
  const days = Math.round(minutes / (24 * 60))
  return days === 1 ? 'yesterday' : `${days} days ago`
}
