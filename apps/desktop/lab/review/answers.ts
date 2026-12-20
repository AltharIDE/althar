import { CAPTIONS, P } from './story.ts'

/*
 * What an agent says when asked about some lines: the rationale where the
 * task's record has it, citing each source, or what the code says where the
 * record is silent, and saying so. A real build would have a quick agent
 * read the record and the lines; here each answer is written for a stretch
 * of lines, and the stretch that overlaps most with what was picked answers.
 */

export interface Answer {
  readonly text: string
  /** The record's sources it rests on, by id; none where it is read from the code alone. */
  readonly sources: ReadonlyArray<string>
}

interface Anchor {
  readonly path: string
  readonly from: number
  readonly to: number
  /** Lines of the file as it was: what was taken out. */
  readonly old?: boolean
  readonly answer: Answer
}

const ANCHORS: ReadonlyArray<Anchor> = [
  {
    path: P.watcher,
    from: 19,
    to: 20,
    answer: {
      text: 'A round is one call for most projects now, so it costs a fraction of the old poll; reading every 45 seconds rather than every minute means a failure reaches the lead a little sooner than before. Bitbucket’s hosting asks for 90 seconds, as it still pays a call per pull request.',
      sources: ['every', 'bitbucket'],
    },
  },
  {
    path: P.watcher,
    from: 22,
    to: 24,
    answer: {
      text: 'This is what fixes what you asked about. The poll per pull request made 28 calls a minute on althar and GitHub’s secondary limit refused them. The heads go in calls of the host’s `checksPerCall`: 50 on GitHub, so one call a round.',
      sources: ['brief', 'limit', 'plan1'],
    },
  },
  {
    path: P.watcher,
    from: 26,
    to: 27,
    answer: {
      text: 'Only a change to red wakes the lead: a head that was red in the round before has woken it already. A round that heard it running counts as not failed, which is why the follow-up’s key below matters too.',
      sources: ['twice'],
    },
  },
  {
    path: P.watcher,
    from: 30,
    to: 43,
    answer: {
      text: 'Checks are kept on the link’s snapshot because the window already reads them from there: the card needed no new read, only when they were seen. A head missing from the answer was pushed over since, and the next round hears its new head.',
      sources: ['plan2', 'plan4'],
    },
  },
  {
    path: P.watcher,
    from: 44,
    to: 51,
    answer: {
      text: 'The review found the lead woken twice when a check failed, was run again and failed the same way. Keying the follow-up by the head and the failing checks, sorted, makes the second the same follow-up, so it is owed once. Being keyed is also what makes it safe to give again after a restart.',
      sources: ['twice', 'twiceFix', 'afterRestart'],
    },
  },
  {
    path: P.watcher,
    from: 53,
    to: 57,
    answer: {
      text: 'A refused round is logged as a warning and dropped; the next round, 45 seconds later, tries again, and other hosts carry on. While a host refuses, the card keeps its last checks with an older “Checked” time, and neither you nor the lead is told why.',
      sources: [],
    },
  },
  {
    path: P.watcher,
    from: 59,
    to: 69,
    answer: {
      text: 'A loop per host rather than one for all, so a host that is slow or refusing holds back only its own pull requests. A host connected while Althar runs gets its loop as it connects, through the background registry rather than a fork of its own.',
      sources: ['plan2'],
    },
  },
  {
    path: P.bitbucket,
    from: 1,
    to: 40,
    answer: {
      text: 'Bitbucket can only read one commit’s statuses a call. So its `checksPerCall` is one, and its loop runs every 90 seconds, which keeps 30 open pull requests under its 1,000 calls an hour. Past about 37 it would be refused again.',
      sources: ['bitbucket'],
    },
  },
  {
    path: P.migration,
    from: 4,
    to: 7,
    answer: {
      text: 'The review found `openHeads` reading every link on the connection, merged ones too: 4,100 rows each round on althar, to find 28 open ones. A partial index of open links, by connection and age, makes a round read only those.',
      sources: ['scan', 'scanFix'],
    },
  },
  {
    path: P.migration,
    from: 1,
    to: 2,
    answer: {
      text: 'When checks were last read, for the card’s “Checked 1 min ago”. Null until the first round hears it, so a link kept before reads as never checked.',
      sources: ['plan4'],
    },
  },
  {
    path: P.snapshots,
    from: 56,
    to: 72,
    answer: {
      text: 'Found by the index the migration adds, open links only, oldest first, so the oldest pull requests go in the first call. A link kept before snapshots named their head is left out until it is pushed again.',
      sources: ['scan', 'scanFix'],
    },
  },
  {
    path: P.contract,
    from: 2408,
    to: 2414,
    answer: {
      text: '`seenAt` is optional because a newer window may talk to an older workspace that doesn’t send it, as the phone often does; the wire check refuses a required field there.',
      sources: ['optional'],
    },
  },
  {
    path: P.appear,
    from: 21,
    to: 34,
    answer: {
      text: 'A Live listener heard a failure only while the runtime ran: one published just before a restart was lost. A follow-up is owed in the same write as the checks, kept until done, and keyed by the head, so giving it again after a restart is safe.',
      sources: ['afterRestart', 'listeners'],
    },
  },
  {
    path: P.listening,
    from: 84,
    to: 128,
    old: true,
    answer: {
      text: 'Plan step 3. The poll per pull request goes, and its jitter with it, which only existed so a hundred polls didn’t land in the same second. The Live publish goes too, which lowers the count of Live listeners the project keeps falling.',
      sources: ['plan3', 'listeners'],
    },
  },
  {
    path: P.ghChecks,
    from: 19,
    to: 34,
    answer: {
      text: 'Each head is an alias of its own, so a head the repository no longer has comes back null for itself rather than failing the query for all 50. The owner, repository and sha go in as variables, never written into the query.',
      sources: [],
    },
  },
  {
    path: P.gitlab,
    from: 16,
    to: 42,
    answer: {
      text: 'GitLab has no call for several commits’ pipelines, so it reads a project’s latest 100 and picks each head’s from them: one call per project a round, two projects at a time.',
      sources: ['plan1'],
    },
  },
  {
    path: P.words,
    from: 30,
    to: 40,
    answer: {
      text: 'The lead is told which check failed, or how many, and pointed at `read_checks`, the tool that reads a check’s log, so its first move is to read it rather than ask.',
      sources: [],
    },
  },
  {
    path: P.checksWait,
    from: 60,
    to: 70,
    answer: { text: 'Plan step 4: the card says when checks were last read, so stale checks look stale.', sources: ['plan4'] },
  },
  {
    path: P.measures,
    from: 12,
    to: 18,
    answer: { text: 'Taking out the Live listener lowers the count of them by one; the count may only fall.', sources: ['listeners'] },
  },
]

/** What answers a question about lines `from`–`to` of a file: the written answer they overlap most, else what the code says. */
export const answerFor = (path: string, from: number, to: number, old = false, hunk?: string): Answer => {
  const overlap = (anchor: Anchor) => Math.min(anchor.to, to) - Math.max(anchor.from, from) + 1
  const best = ANCHORS.filter((anchor) => anchor.path === path && (anchor.old ?? false) === old && overlap(anchor) > 0).toSorted(
    (a, b) => overlap(b) - overlap(a),
  )[0]
  if (best !== undefined) return best.answer
  const caption = hunk === undefined ? undefined : CAPTIONS[hunk]
  return {
    text: `${caption === undefined ? 'These lines carry the change along.' : caption.replace(/…$/, '.')} Nothing in the task’s conversation, plan or review speaks to them.`,
    sources: [],
  }
}
