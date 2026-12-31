# Reviews

Who reviews a task's change and how the rounds go, an explicitly chosen review after a
change merges, reviews of other people's pull requests, and what a pull
request shows of the review and of the work: the seal, the screenshots
comment, and Outputs. How review steps run is in
[05](../architecture/05-workflow-engine.md); reviewing someone else's pull
request is in [06](../architecture/06-integrations-and-skills.md).

**Replaces:** ADR-076,
ADR-077,
ADR-079. It also holds the
review parts of
ADR-034,
ADR-035,
ADR-050,
ADR-097
and
ADR-102,
which live in [tasks](tasks.md), [agents](agents.md) and
[what agents may do](what-agents-may-do.md).

## Who reviews

A change's plan names its reviewer: an agent, a model and an effort, beside
the lead. The coordinator picks them by the person's preferences first, then
by the models' scores ([agents](agents.md)):

- **GPT-6.1 Sol or Terra** reviews first, with Sol at medium effort for large
  or risky changes.
- **DeepSeek V4.1 Flash on OpenCode Go** reviews when those are out. OpenCode
  Zen is only the backup for Go.
- **Never GPT Luna.**

The person can change who reviews at any time, either way, as Change the
team does, or by telling the task's lead or the coordinator (a task is a
conversation plus parts: the person's note of 12 November). A review under
way finishes with the reviewer it started with, and the next round takes the
new one. Once a review of the task **ran to its end** (it passed, or went on
to the run's ending), or the task merged, the reviewer named reads what ships
next (`reviewerChange` says `next_ship`): nothing locks it.

### A skipped review is not a done review

A review that was **skipped**, taken off, never planned (a prototype's plan
has none), or planned for after a merge that hasn't come (the fast lane's, or
a plan made before Prototype lost its review) is not a done one: the person
adds a reviewer from Change the team, and picks its model; a lead on its own
task and the coordinator do the same with `change_part` (`checked_by`) and
`change_lead`, as one path (`Runs.changeTeam`, `reviewerChange`). Added
before the work ships where the plan read it only after the merge, it reads
it before now, and nothing reads it after the merge.

Adding one where the work is up in an open pull request starts a review
round on the task's current head (`reviewHead`, a Ship run that only
reviews: `ships.reviewOnly`), once the lead's turn is over: it reads only
what changed since the last review where one ran, else the whole change. Its
findings go to the lead to settle as any round's, before merge or Ship. Work
that still waits for Ship doesn't hold it back: the round reads the branch as
it stands, that work too, and sends nothing up. Where the work isn't up in a
pull request yet, as a prototype's branch, Ship runs the review before it
sends the work up.

### An agent offers the review, as the work turns real

No rule offers a review. Where the person asked for the change, a review or
a pull request, the lead or the coordinator puts it on at once
(`change_part`, preset Change or `checked_by`): nothing asks them twice. A
lead or the coordinator offers one, with `offer_review`, only where what the
person said may turn work with no review into a real change without saying
whether they want it reviewed. The offer is a quiet line in the thread where they
said it ("Add a review?", or "Add a review of “…”?" in the coordinator's),
with Add and No thanks. Its reviewer is the one the project's rules would
pick, the strongest free model and another maker's than the lead's
(`Limits.free`), unless the agent names one. It adds nothing by itself.
Add goes through Change the team's command. No thanks (`DeclineReview`)
turns it down, and it isn't offered again (`task.review_offer_declined`):
the tool refuses after that. A review put on while an offer stands answers
it too (`task.review_offer_accepted`), so taking that review off again
before it runs doesn't bring the offer's buttons back. Changing a plan's
ending to a pull request from the plan controls, or Althar opening one,
offers nothing by itself: the person said it there without a word to an
agent, and Change the team has the reviewer beside it. The line reads the task's card (`reviewOffer`,
while the offer stands) and, once answered, says who reviews it or that
there's no review. A task with a review, one that's merged, or a review of
someone else's pull request isn't offered one.

## How a review round runs

- **The reviewer reads a copy, not the lead's worktree:** a throwaway copy of
  the worktree as it stood when the round began, at
  `<project>/.review/<task>/<repository>`, with the lead's evidence beside it
  (`.evidence`). Whatever the reviewer does lands in the copy, and the copy
  doesn't move if the person talks to the lead meanwhile. A reviewer
  starts without the copy's agent settings and hooks: Claude Code starts in it
  with the person's own settings alone, as Althar's own Copilot agent does with
  none; every other agent starts beside it, in the folder that holds the copy,
  which is in no repository, and is told where the copy is and to read its
  AGENTS.md or CLAUDE.md. On a worker, only an agent that starts in the copy
  reviews; another reviews on the workspace, and the thread says so.
- **The reviewer files findings; the lead settles each one,** in
  `finish_step`: fixed, with a line saying what changed and the commit that
  made it, or set aside, with the reason. A set-aside finding with no reason
  counts as unsettled.
- **A fix is checked only where it needs it, never by another whole review**
  (a task is a conversation plus parts, [tasks](tasks.md#changing-parts)):
  - **A tiny fix isn't read again:** ten changed lines or fewer, every one in
    a file a finding of that review named, read against the copy the review
    read. The task goes on to its ending, its seal kept, and the folded
    review names the files.
  - **A bigger fix gets one short check** by the same reviewer: told it is
    a check of the fixes, not another review, it reads only what the fixes
    changed (`git diff` from the copy it read) against its findings, and
    reopens only one a fix didn't settle.
  - **A finding the check reopened** goes back to the lead once more, and
    that second fix isn't read again.
- **When a check finds more** and the lead settles it, the person's "When a
  check finds more" setting decides. By default, "Carry on when every
  finding is settled": the task goes on to its ending with the second fix
  unreviewed, and the person decides on any merge. Its thread and pull
  request say the last fixes weren't reviewed, and it carries no seal. With
  "Ask me", or with findings still open, the task is stuck in Needs you for
  the person to say. The old "Review rounds" setting is kept as it was and
  read by nothing.
- **The person can skip a round's review** from the task's menu: a review
  under way stops, and a round whose lead is done concludes. The next round
  has its review again, and a skipped review can be added back until the
  task merges ([above](#a-skipped-review-is-not-a-done-review)). Skipping a
  check of fixes accepts those fixes without reviewing them: the pull request
  says the last fixes weren't reviewed and carries no seal. Skipping the
  first pass creates no review record.
- **Ship is reviewed as the plan says,** where it has a reviewer before the
  work ships: one pass over what came after the commit the last review read,
  found by its tree, as pushing may have credited it since. What the person's
  turns with the lead committed and any fix for checks in between are in it
  ([tasks](tasks.md#rounds-back-to-work-and-shipping-again)).
- **No agent approves its own work.** Approving a pull request a task opened,
  making a commit status or a check run, and dismissing a review are refused
  to agents ([what agents may do](what-agents-may-do.md)).

## An explicit review after merge

A Small change keeps its configured review before Ship. Its size only
removes the countdown: it never schedules or proposes a review after merge.
The built-in Small change preset follows that same rule.

The person can explicitly choose after-merge timing, by changing Checked by,
with `review_after_merge`, or through a custom preset that says `after`.
That review remains available, as does the review owed by Merge now. When
such a pull request merges, **the task's own reviewer reads what merged, in
the same task** (`mergeReviews.ts`):

- It is owed as the merge is heard, kept before it is tried
  (`merge_reviews`), and started in a thread of the task's own
  (`merge_review`), on a copy at the merged head, from what the last review
  read. Settling spares it, and a restart starts it again.
- It reports in the task's thread, naming the pull request it read. Nothing
  is posted on the merged pull request.
- **Nothing found** is a line in the thread, and nothing more.
- **What the project's rule brings back** puts the task back in Needs you,
  "Review found 2 after #715 merged", with **Fix it**, which hands the
  findings to the lead as the person's word and ships its fix as a new pull
  request after the merged one once its turn ends, and **Leave it**, which
  closes them. Agents answer it on the person's word with
  `answer_review_after_merge`.
- **What it doesn't bring back** ends as the same quiet line as nothing
  found ("Review · … · 2 findings · None major"), its findings readable
  there, and nothing waits on the person; its Outputs say "Reviewed by", not
  "Changes asked by".

### What the review after a merge brings back

A project rule says it (`afterMergeReview`, on the project's Settings ›
Tasks, under How they go; `read_settings` and `change_settings` reach it as
`project/tasks`):

- **Bring back major findings** (the default, and what a project made before
  the rule has): the reviewer reads what merged, and only `blocking` and
  `major` findings bring the task back. A review whose findings are all
  `minor` or `nit` ends as a quiet line. Its brief tells the reviewer so,
  so it doesn't pad the review with small things.
- **Bring back every finding:** any finding brings it back, as before the
  rule.
- **Don't review it:** no configured review is owed after the merge. A
  review configured before Ship is unaffected.

New projects start from a default in Althar's Settings › Tasks (`althar/tasks`,
`new_project_after_merge_review`), as the other new-project rules do.

**An explicit task choice may say otherwise** for its current unmerged change: keep a review after
its merge where the rule has none (it brings back what Major only does), or
drop it where the rule has one (`review_after_merge` on the person's word,
`SetReviewAfterMerge` from the window, kept as `task.after_merge_review_set`).
Asking for that review also sets its configured reviewer to after-merge
timing before stopping any pass already running before Ship. Its card reads
what holds (`afterMerge`). A later open pull request may choose differently.
Earlier merges keep their saved decisions, including a decision that no review
was owed; a later choice cannot create retrospective debt for them. Older
known merges without a saved decision are reconciled under the old timing and
rule before the new choice is recorded. The task's choice is shared by its
repositories, so it cannot change while a review owed before a merge still
waits for its merged head; that debt keeps the existing rule-at-merge behavior.
For an explicitly deferred review, the redesigned card's Review stop lets the
person choose Before it merges, After it merges, or No review. It shows the
review's state and finding count (`reviewAfter`); See findings opens its report
in the thread. A new size-only Small change keeps its configured before-Ship
review and offers no after-merge timing menu.


The rule and the task's word are **read when the merge is heard**, not when
Althar starts, and what the review brings back is kept on it then
(`merge_reviews.reviewer`, `bringsBack`), so the reviewer's brief and its
report read the same rule, whatever changes meanwhile.

What Merge now merges with commits not shipped is reviewed after the merge
the same way, where the task has a reviewer, and brings back what the rule
says; an explicitly after-merge plan's review is dropped by Don't review it.

The review after a merge isn't owed where the plan named no reviewer, where
the rule or the task's word says none, or where the pull request closed
without merging. "Before it merges", from the Review stop on the small
change's card (Make it a full task), moves its review back before the
merge.

Size is not review policy (the person's note of 13 November). Older stored
timing and already-recorded debt cannot always be attributed to size or an
explicit request, so they are preserved; new plans record size separately
from timing. No prose or tool-history inference changes an old task.

A pull request opened without a review before it has no review seal or
review section; an explicitly deferred pass does not claim to have read it
before publication.

## Reviewing someone else's pull request

The coordinator starts a review with `review_pull_request`. It is a task of
its own kind.

- **Its lead reads a read-only copy of the pull request's head** that Althar
  fetched: detached, on no branch, with git running with none of the person's
  config (`addReadCopy`). It runs in reader mode under the reader rules. No
  setup or run touches the copy, and nothing it does reaches the host but the
  draft review the person posts.
- **A review of the repository's own people** gets every lead tool, and its
  commands reach the network as a lead's do. **An outside author's** gets
  the six reading tools.
- **Any model leads one,** Codex's GPT models included. Codex runs what its
  read-only sandbox contains without asking, so as a review's lead it may run
  the pull request's scripts there: offline for an outside author's, writing
  nothing, held by the OS sandbox. That is the sandbox doing its job, not a
  reason to refuse the agent (the person's note of 11 Nov). An outside
  author's pull request starts on an agent with `reviewing.outside` in the
  registry, which Althar starts without the repository's hooks and settings
  (Claude Code, OpenCode and Althar's own Copilot agent); any other, Codex
  included, leads it once the person trusts the pull request fully.
- **An outside author's pull request stays offline.** An outside author is
  someone on a fork, or someone the host doesn't name a member or
  collaborator. The review's commands reach no network, and none of the
  repository's settings, hooks or MCP config load. This sits under "an
  outside author's code doesn't run without the person's word" in
  [what stays](what-agents-may-do.md): a stranger's text can steer the agent,
  and the private code is what a leak would expose. There is no host list
  for it.
- **The lead drafts with `draft_review`:** a verdict, a summary and comments
  on lines, as a card in the task's thread. Nothing reaches the host until
  the person posts it from the card, keeping or dropping each comment and
  choosing the verdict. The lead's verdict is a suggestion, and never Approve
  for the person on an outside pull request. Posting a review on a pull
  request no task of Althar's opened speaks for the person, so it waits for
  them ([what agents may do](what-agents-may-do.md)).
- **"Post reviews of my team's pull requests without asking,"** off by
  default, posts a team member's review as soon as it is drafted. An outside
  author's always waits.
- **Posted, the card folds to a line** with the review's link, and the task
  settles.

### Run it

A review that runs code is a review whose Access moved: "Run it" is the
person's word, from the buttons under its reach line or to its lead, whose
`run_it` only relays it. How far is kept on the review's folder
(`folders.trust`), and the lead starts afresh in the role that gives it,
told to run its tests and its app.

- **The team's own pull request** runs at once, trusted as their code:
  the copy is set up with the recorded setup and files, as a worktree is,
  with the network, and any agent may lead it.
- **An outside author's** asks how far: **Run safely** installs from the
  lockfile with install scripts off, after putting back the base branch's
  registry settings (`.npmrc`, `.yarnrc`, `bunfig.toml`) in place of any the
  pull request changed, copies nothing of the person's setup, and runs its
  commands in the sandbox, offline, with every lead tool and none of the
  repository's agent settings or hooks; what didn't
  install is said, with Trust fully beside it, and so is each of the
  lockfile's entries from a git host or a tarball off a registry that isn't
  in `node_modules` after it (npm's, bun's, yarn's and pnpm's lockfiles,
  `lockOutside.ts`). **Trust fully** runs it as the team's code.
- **Stop running it,** beside how far it trusts the code while it runs,
  takes that back: what its lead started of it stops, its copy is read only
  again, and its lead starts afresh as a reader, told so.
- **"When I say Run it on code from outside the team"** (Settings, Pull
  requests): ask each time, the default, run safely, or trust fully. It only
  answers the question: the code runs once the person says Run it.

### Any task can review a pull request

`add_review` gives a task with work of its own a read-only copy of a related
pull request's head beside its worktree, a folder of its own
(`folders.reviewing`), which its lead drafts a review of with
`draft_review`, as a review task's lead does. The task stays its work's: it
isn't a review task on its card, and posting the review doesn't settle it.

Not built yet: posting on the person's word in the thread (`post_review`),
as well as from the card.

## The repository's review instructions

A team writes down how it wants its code reviewed in the repository, and
every reviewer Althar starts is given it (DEV-319): a change's reviewer, a
check of its fixes, a review after a merge, a review task's lead, a review
an automation started, and a task that took on a review with `add_review`.

- **Two files, in this order:** `REVIEW.md` at the repository's root, which
  Claude Code's own reviews read too, and `.althar/review.md`. Both are
  given where both are there. An empty one is none, and so is one that is a
  link.
- **From the default branch, never from the change under review:** each is
  read from the repository's default branch as its remote has it, by its
  full name (`refs/remotes/origin/main`, so no branch or tag a change names
  `origin/main` is read instead), and from the branch here
  (`refs/heads/main`) only where the remote's isn't there. Never from the
  worktree's head or the pull request's. A change can't rewrite the rules it
  is reviewed by, a pull request from outside the project least of all, and
  a change to them holds from the next review after it merges.
- **After a merge, as the branch stood before it:** the default branch has
  the change once it merges, so a review after the merge reads them where
  the change started: the task's worktree's base commit, or, for a review
  task of a pull request that had merged when Althar fetched it, where its
  change starts (`baseCommit`). Where that isn't known, none are given.
- **8,000 characters in all:** counted in characters, every file of every
  repository together. The file that runs past them is cut at a line's end,
  never inside a character, and said to be cut. Each after it is named as
  not given, and so is one whose start would be under 500 characters.
- **Words in the brief, as the repository's:** a section of its own, just
  before what to look for, quoted and named as the team's words rather than
  Althar's. They allow nothing: what the reviewer may do, and how it
  reports, stay as its role has them, and where they ask for anything its
  role there doesn't let it do, the reviewer leaves it and says so.
- **The review says what it went by:** its report keeps each file it was
  given (`instructions`: the repository, the path, the branch, whether it
  was cut), and its line in the thread opens to "Reviewed with `REVIEW.md`
  from `main`." above its findings. A review draft keeps them as it is
  drafted (`review_drafts.instructions`), and its card has the same line
  above it until it is posted or discarded. Both are read again when the
  review reports or drafts, by the same reading its brief used: the same
  repositories (a change's ready worktrees; the merged pull request's; the
  one copy of the pull request a draft is of), from the same commit, so only
  a file the default branch changed meanwhile is named as it now stands.
  Where git can't read them then, the report fails as it would where the
  store can't be read, and the reviewer tries again.
- **No file, no change:** the brief, the report and the card are as before.

Not built yet: `REVIEW.md` files in the folders above a changed file, which
Claude Code also reads, each read from the default branch the same way; and
a link from the line to the file on its host.

## What a pull request shows of its review

Where a task's change had a review before its pull request opened, and the
person has the seal on, the description (`pullRequestReview.ts`) carries:

- **A seal** at its head, floated right, naming the reviewer, the number of
  passes, the commit the last pass read and the day.
- **The review, folded,** after the lead's description: "Reviewed by GPT-6.1
  Sol in 3 passes, at `2f67c42`". Under it, what changed after review, each
  in the lead's words with its commit; what was looked at and kept, each with
  the lead's reason; and a line naming the model that built the change and
  the one that reviewed it.

It gives no counts of findings and no severity: the person said the counts
matter to nobody. A commit is shown only where it is one the lead made
settling that pass, and the sha is the one the host has after crediting. The
commit the last pass read must hold the tree it read, or there is no seal.
Where the code changed after the last pass, there is no seal either, and the
folded review says the last fixes weren't reviewed, unless every fix after
it was tiny: then the seal stands, naming the commit the last pass read, and
the folded review names the tiny fixes under "Fixed after it, too small to
read again".

- **The site draws the seal:** a Worker route, `/seal/<look>.svg`, renders
  the kit's pure drawing (`packages/ui/src/seal`) from its query, with glyph
  outlines instead of fonts, because an `<img>` loads none. It is drawn in two
  inks for light and dark, picked by `<picture>`, so **the seal goes only on
  GitHub**; GitLab's support for `<picture>` is uncertain. The folded review
  is plain HTML and goes on both.
- **Settings › Pull requests** has "Review seal on pull
  requests", on by default, with three looks to pick from (ring by default).
- **Written once,** when the pull request opens; the hosts' connectors can't
  edit a description. Rounds after it opened don't change it. A failure to
  read the review never holds the pull request up: it opens without it.

The seal depends on althar.ai being up when a host first fetches it; host
image proxies keep it after.

## Screenshots on the pull request

- **What goes is what Outputs shows.** One durable collection (`evidenceGallery`) holds
  each view once, as last reported. Outputs, the latest conversation handoff
  and the pull-request publisher read that collection. Conversation paging
  does not change it.
- **One comment, written anew** as they change, rather than a new comment
  each time. Earlier pictures of a view are folded away under the current
  ones. A hidden mark finds the comment again; a deleted one is posted again.
  It is signed as Althar's, so listening doesn't read it to the lead.
- **An edit notifies nobody,** so where someone reviewed after it was last
  written and it changed, a one-line comment says how many changed, with a
  link.
- **Uploaded to the host, nowhere else:** GitHub through the uploads endpoint
  its CLI uses, GitLab through the project's uploads, so pictures keep the
  repository's access. Each picture goes up once, by its digest. GitHub
  Enterprise Server and Bitbucket take no such upload, so the control isn't
  offered there.
- **By hand, or by a project rule.** "Post screenshots to pull requests
  automatically" (`postScreenshots`) is off by default. Off, Outputs offers
  "Post to PR #142" quietly, opening the screenshots to keep or leave out; on,
  it says "Synced to PR #142". Once posted either way, the comment follows
  Outputs. A view the person left out stays out of that pull request.

GitHub's upload endpoint isn't in its REST documentation, so it may change.
An upload can't be taken back, which is why the first post by hand confirms
what goes.

## Outputs show the change as built

- **The lead says what each picture is,** in `finish_step`'s evidence: a
  `view`, a short name it keeps for a view of the work as built, so a later
  picture replaces it; or `option`, for a direction the person chooses
  between, or an exploration. A change's options stay in the thread and never
  reach Outputs or the pull request. A prototype's Outputs are its
  directions.
- **Follow-ups patch the collection.** A stable `view` identifies a screen or
  state independently of its caption and filename. New images update that
  view in place or add another; omission never removes an unrelated view. A
  detail crop supplements a fresh capture of the affected panel in context.
- **Retirement and redesign are explicit.** `finish_step.gallery.remove`
  retires named views, `invalidate` keeps them visible as needing another
  capture, and `mode: replace` deliberately starts a different selection.
  These edits require `expected_gallery_revision` from `read_gallery`; a
  stale revision, an unknown view or conflicting edits refuse the handoff.
- **Provenance survives.** Older captures remain visible with “From an earlier
  update”; invalidated views say “Needs a new capture”. The stored time is
  when evidence was reported, not proof of when it was captured or which
  commit it depicts. PR images carry that report time, and the header names
  the PR head rather than claiming every image depicts it. Failed retakes
  keep the last usable image and mark it for another capture.
- **One incremental projection.** `evidence_galleries` checkpoints immutable
  reports by thread and sequence. Reads replay only newer reports through a
  partial index, in a transaction. The gallery is sent separately from the
  newest 200 reports; the latest completed handoff renders it in full, while
  older handoffs keep their historical attachments. Rebuilding the checkpoint
  yields the same collection.
- **Existing tasks retain their selection.** Reports made before this protocol
  replay the old selection rules; the first new handoff patches that
  baseline. Discarded prototypes do not reappear on migration. Original
  reports and their artifact links remain in the conversation history.
- **Record motion as GIF.** GIF recordings retain their original bytes and
  upload once by digest like stills. Galleries use a bounded still poster
  decoded by the browser; the lightbox offers Play and Pause, starts paused
  and stops when changing images. This also respects reduced motion. Video
  containers are not accepted: convert a short demonstration to GIF.


## Changes

- 28 Dec 2026: an outside author's pull request starts on an agent with `reviewing.outside` in the registry, and on any other, Codex included, once it is trusted fully; Run safely loads none of its agent settings or hooks; and a task's reviewer starts without those of the branch it reviews.
- 6 Dec 2026: every reviewer is given the repository's own review instructions, `REVIEW.md` and `.althar/review.md` from its default branch, and its report or draft names them ([The repository's review instructions](#the-repositorys-review-instructions), DEV-319).

- 20 Nov 2026: GitLab review posting publishes the summary and inline comments together from draft notes. Existing unpublished notes stay private until their author handles them.

- 13 Nov 2026: a task keeps a persistent visual collection across amendments, with explicit retirement and GIF playback.

- 8 Nov 2026: written from the ADRs under Replaces.
- 8 Nov 2026: the limits sweep (#696) built: a review of the repository's own people gets every lead tool and the network.
- 9 Nov 2026: a fix is checked only where it needs it, tiny ones not at all, and Ship is reviewed from where the last review left off (a task is a conversation plus parts, [tasks](tasks.md#changing-parts)).
- 10 Nov 2026: Run it, safely or trusted, with its setting; any task can review a related pull request beside its own work (a task is a conversation plus parts).
- 10 Nov 2026: Stop running it; Run safely names the lockfile's entries from a git host or a tarball that didn't install.
- 11 Nov 2026: any model leads a review of someone else's pull request; the refusal of agents that "can't be held to reading only" is gone.
- 12 Nov 2026: a reviewer changes at any time, either way: one changed after a review ran, or on a merged task, reads what ships next; a review never run, the fast lane's before its merge included, isn't a done one; a lead changes its own task's reviewer; where the person asked for a review or a change, it goes on at once rather than as an offer.
