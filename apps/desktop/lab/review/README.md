# Review lab: a guided review of a change

A prototype of a review that helps someone understand a big change, rather
than scroll a diff in path order: where to start, how the architecture moves,
why a line is the way it is, and what the change made beside its code.

The lab is the whole desktop app in the browser, on made-up data. It opens on
a task whose pull request is ready, "Watch pull request checks once per host"
(PR #1612, 25 files, +352 −86), with its change view open. Two seams in the
source as it is served put the lab's directions where that view opens
(`vite.config.ts`); everything else is the app as it is, and the directions
draw with the kit's own `Diff`, `Path`, `Delta`, `Segmented`, `Checks`,
`Markdown`, `HoverCard` and `Button`.

```sh
cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/review/vite.config.ts   # http://localhost:6231
```

The bar under the window: **0** is today's change view, **A–E** the
directions; **T** dark, **W** the app's narrowest window. Inside a direction,
**J** and **K** go on and back. Esc closes the review; ⌘D (Ctrl+D) opens it
again. `?direction=b&at=followUps` opens a direction at a place.

`node lab/review/shoot.mjs` (from `apps/desktop`, the lab running, outside an
agent's sandbox) takes a screenshot of each direction into `lab/review/shots`,
which git ignores; `node lab/review/shoot.mjs b-map` takes only that one.

The made-up change is a believable one for althar: each open pull request
polled its own checks once a minute, and with 28 open GitHub's limit refused
them. Now one loop per host reads them all in one GraphQL call, keeps them on
the link, and wakes a lead once through a follow-up rather than a Live
listener. It touches connectors, the runtime's workflow and records, a
migration, the contract, the kit, words, docs and tests (`change.diff`). The
task's record (`record.ts`) holds what the person asked, the plan, what the
lead said, and two review findings with the commits that fixed them.

## What others do

- **Linear Diffs, Guided Reviews** (May 2026; on mobile Nov 2026). A **Guide**
  tab beside the **Diff** tab "breaks the diff into chapters that follow the
  order the work was reasoned through", "surfaces the core parts of an
  implementation first" and groups "supporting or lower-signal changes
  separately". Each section pairs "a high-level explanation of *why*" with its
  diffs. On a phone you read one section at a time and can send a fix back to
  an agent. Files are marked viewed and can be hidden. No diagrams, no
  question-asking in place.
- **CodeRabbit's review interface** (May–June 2026). Changes are grouped into
  **cohorts** ordered by dependency (schema → business logic → call sites →
  front end → unit tests → integration tests), each split into **layers**
  anchored to line ranges, each with its own summary. Mermaid diagrams
  (sequence, state, ER) appear only "for layers that need them". Three panes:
  cohorts and layers, the diff, per-range context synced to scroll. J/K and a
  focus mode. Chat "right where they're already working", and "Code Peek" for
  a symbol's definition and uses inline.
- **Devin Review** (Jan 2026). "Groups together changes that are logically
  connected, orders the hunks of code, and explains each hunk, so you can
  review from top to bottom", against GitHub's alphabetical list. It detects
  moved and copied code instead of delete-and-add. **Guide view** or a file
  tree. Select new lines and "Add to Chat" to ask about them. Bugs carry
  states: needs your attention, Devin is fixing, fixed, invalidated.
- **GitHub.** Copilot **change groups** (public preview, Oct 2025) organise a
  pull request into groups such as refactors, config and tests in the new
  Files changed page, which became the default in Jan 2026. Copilot Chat on a
  pull request explains it, and Copilot code review runs as an agent. Earlier,
  GitHub Next's Copilot for Pull Requests (2023) wrote a step-by-step
  `copilot:walkthrough` with links into the code. I found nothing yet that
  sets a reading order.
- **CodeSee review maps.** Drew a pull request's changes over the
  codebase's dependency map, posted as a picture on the pull request, with
  tours through it and a file's diff a double-click away.
- **Research, 2025–26.**
  - *Breaking the Alphabet* (ICSE 2026, 1,355 developers): only 10.2% find
    alphabetical order right; 57.6% say it adds context switching and
    fatigue, 63.9% worry it makes them miss bugs; 66% want to order files
    themselves, and dependency-aware grouping is the top request.
  - *Does Order Matter?* (330k pull requests): files shown later have more
    latent bugs, and each extra file cuts the odds a file gets any comment by
    about 8.7%. The authors ask for dependency grouping, risk-first order and
    per-file coverage shown to the reviewer.
  - *Not One to Rule Them All* (23k pull requests): 44.6% of reviews already
    go out of order, by largest diff, by closeness to the title and
    description, or tests first. No single order fits every change.
  - *CG-Diff* (UCSD, Sep 2026): around 40% of pull requests are mostly one
    connected call graph, and a callee is often in another file from its
    caller. Small linear call-graph slices helped people "get their bearings
    before reading code in depth". A whole graph overwhelms, a function
    repeated across slices disorients, and changes outside functions (imports,
    globals) get missed.

What's worth taking:

1. **Hunks, not files, in reasoning order, with the core first** (Linear,
   CodeRabbit, Devin). A file is the wrong unit: `checksWatcher.ts` is
   chapter 1, but the line in `runtime.ts` that starts it is chapter 1 too.
2. **A line of why on each part.** Everyone does it, and it is what makes
   order readable.
3. **Diagrams only where they earn it, small, of what changed** (CodeRabbit,
   CG-Diff, CodeSee). Not the codebase, and not the whole call graph.
4. **Ask in place, about the lines you're on** (Devin, CodeRabbit).
5. **Coverage made visible** (the research): what you've read, and what
   nobody looked at.
6. **Generated and moved code out of the way** (Linear, Devin).

What Althar has that none of them do: **the task's record.** The others
infer the *why* from the diff. Althar has the person's request, the plan, the
lead's own reasoning as it worked, the review's findings and the commits that
fixed them. An explanation can cite those, and say plainly when the record is
silent, which is itself the most useful thing a reviewer can learn.

## What the app has today

The change view (⌘D, or a file on the Outputs card): every file over the
whole window, the files a review's findings name first, then the rest in path
order, generated ones last and folded; markdown as a page with its change
marked; a line's number picks it for a comment to the lead. It is direction
**0** on the bar.

## The directions

All five sit where today's view opens, in the same frame, and share one
thing: **ask in place**. Pick a line's number (Shift for a range), or select
words in any diff and press **Why this?** beside them. The answer streams in
under the lines, naming its sources (the plan, the lead at 14:20, review
finding 1, commit 9c41e0a), each quoted on hover, or saying "Not in the task's
record: read from the code". Ask more from there, or turn it into a comment
to the lead.

- **A · Chapters.** The change as a guide in the order the work was reasoned
  through. *In brief* first: what you asked, what changed in two lines, and
  the numbers that moved (28 calls a minute → 1.3; woken each minute → once).
  Then seven chapters of hunks, each with its why and each hunk with a line
  of what it does, and the generated files folded last. The outline keeps
  your place and what you've read. Closest to Linear and CodeRabbit, plus the
  record.
- **B · Map.** The change drawn over the project's layers (window, contract,
  runtime, code hosts, database): modules new, changed or as they were, ties
  added in green and taken out dashed red, with Before and After to see each
  side alone. The reading order is numbered on the map. Pick a module and it
  opens beneath: where it sits, the ties it gained and lost, its hunks.
- **C · Flow.** The change as what happens when it runs: one round of the
  watcher as a sequence between the timer, the watcher, GitHub, the link
  snapshots, FollowUps, the lead and the window. Before draws the per-PR poll
  it replaced. Pick a step and only the lines that do it open beside it.
- **D · Calls to make.** The review as the few decisions only you can make,
  riskiest first: a host refusing rounds shows nothing but an older time
  (which the record never mentions, and says so); Bitbucket still costs a call
  per pull request; a re-run that fails the same way doesn't wake the lead
  again; 45 seconds of delay. Each shows what it costs, what the record says,
  and the lines it rests on; answer *Fine as it is* or *Ask the lead*, and
  questions go as one message. The rest is routine, a line per chapter.
- **E · What it made.** The review starts from what the change produced,
  drawn as itself: the Outputs card before and after, what the lead is now
  told, the wire's new optional field, the table's new column and index, the
  tests as a spec (added and taken out), the decision record rendered, and the
  plan beside what was done (and what the review added beyond it). The code
  behind each is a press away.

## Open questions for you

1. **Which shape leads?** A guide you read through (A), a picture you start
   from (B, C), or decisions you answer (D, E)? They combine: D's calls could
   be the last chapter of A; B's map could be A's *In brief*.
2. **Map or flow, or both?** B shows how the structure moves; C shows how the
   behaviour moves. For this change C is the clearer story; for a refactor B
   would be. Should the agent pick the diagram the change calls for, as
   CodeRabbit does?
3. **Where does it open?** In place of today's change view, as a tab of it
   (Linear's Guide | Diff), or on the Outputs card before you accept? And for
   a small change (three files), no guide at all?
4. **How sure must an answer be?** Answers cite the record and say when they
   read the code alone. Is that the right line, and should "never came up in
   the task" be raised by itself, unasked, as D does?
5. **Who writes the guide, and when?** The task's lead as it finishes (it
   knows why), a reviewer agent, or on demand when you open the review? The
   lead knows the reasoning but grades its own work.
6. **Does reading count?** A's "4 of 7 read" and D's "2 of 4 answered" track
   attention. Should Accept say what you didn't open, or is that pressure?
7. **Reviewing others' pull requests.** On a pull request with no task behind
   it there is no record, so answers would come from the code alone. Worth
   the same view?
8. **The artifacts.** E draws the card, the message, the wire, the table and
   the tests. Which of these should Althar draw for every change, and which
   only when the change touches them?
