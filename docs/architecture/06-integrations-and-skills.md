# Integrations and Skills

## Architectural decision

“Integration” currently hides four different architectural relationships.
Althar must model them separately:

| Plane | Purpose | Examples | Authority |
|---|---|---|---|
| `AgentConnection` | Execute agent work | Claude Code, Codex, OpenCode over ACP | Provider owns its session; Althar owns the run |
| `DomainConnector` | Synchronize durable business/domain state | GitHub/GitLab, Linear, Jira | External system owns its resources; Althar owns mappings and workflow state |
| `MCPConnection` | Expose callable tools and resources to an agent | Search, databases, SaaS actions | Tool server owns operation; Althar owns grant and audit |
| `SkillPackage` | Supply procedural knowledge and supporting resources | Review workflow, migration playbook | Package author owns content; Althar owns resolution and permission policy |

Combining these behind a generic “plugin” interface would erase their different
lifecycles, authentication, retry semantics, security boundaries, and UX.

## Domain connector model

A `DomainConnector` handles durable reconciliation with a known external
system. It is appropriate when Althar needs:

- background or resumable synchronization;
- stable mappings between external and internal resources;
- webhooks or cursors;
- field ownership and conflict policy;
- outbound idempotency;
- mutation receipts;
- reconciliation after unknown outcomes;
- first-class product UI.

Core entities:

```ts
type IntegrationConnection = {
  id: string
  provider: "github" | "gitlab" | "linear" | "jira" | string
  accountId: string
  installationId?: string
  principalId: string
  credentialRefId: string
  capabilities: string[]
  status: "ready" | "reauth_required" | "degraded" | "revoked"
  policyRevision: number
}

type ExternalResourceBinding = {
  id: string
  connectionId: string
  projectId: string
  externalType: string
  externalId: string
  externalUrl?: string
  localType: string
  localId: string
  mappingRevision: number
}

type ExternalMutationReceipt = {
  id: string
  commandId: string
  connectionId: string
  externalOperation: string
  idempotencyKey?: string
  requestDigest: string
  externalRequestId?: string
  status: "accepted" | "confirmed" | "rejected" | "unknown"
  observedAt: string
}
```

Also persist:

- `ExternalIdentity` for actor/user mapping;
- `SyncCursor` for pull-based checkpoints;
- `WebhookSubscription` and expiry when applicable;
- `ExternalObservation` for source-stamped inbound facts;
- `ReconciliationIssue` for divergence requiring policy or human input.

## Synchronization semantics

Every connector defines a field-ownership table before it writes externally.

Example:

| Field | Authority | Inbound behavior | Outbound behavior |
|---|---|---|---|
| Issue title | External tracker by default | Update projection and record source revision | Only explicit user/workflow mutation |
| Althar run status | Althar | Never overwritten by tracker | Optionally summarized into a dedicated external field/comment |
| Assignee | Configured per project | Import and map external identity | Require mapping and permission |
| Workflow evidence | Althar artifacts | External links become observations | Publish a link/summary, not canonical bytes |
| External issue state | Tracker | Cursor/webhook observation | Idempotent requested transition |

“Bidirectional sync” without field ownership is a loop generator, not a
feature.

### Inbound path

1. Verify webhook signature, timestamp, tenant, and subscription identity.
2. Deduplicate by provider delivery ID plus payload digest.
3. Persist the raw metadata required for audit, with secret/body redaction.
4. Convert into provider-stamped observations.
5. Apply the connector's mapping and field-ownership policy in one command.
6. Advance the cursor/subscription checkpoint only after commit.
7. Reconcile periodically because webhooks can be delayed, duplicated, or
   missed.

### Outbound path

1. Create an Althar command and durable mutation intent.
2. Evaluate actor, connection, project, and field-level policy.
3. Attach a provider-supported idempotency key where available.
4. Perform the network operation outside the database transaction.
5. Store the response/request ID and a mutation receipt.
6. Confirm via read-after-write or later inbound observation.
7. If the response is lost, classify the effect `unknown` and reconcile before
   retrying a non-idempotent action.

Outbound comments and descriptions include a stable origin marker in metadata
where supported. Inbound processing recognizes that marker to prevent echo
loops without ignoring legitimate human edits.

### Backpressure and rate limits

Connectors use:

- per-connection queues and concurrency limits;
- provider retry/reset hints;
- exponential backoff with jitter;
- bounded batch sizes;
- priority for interactive actions over background hydration;
- circuit breakers for authentication and systemic failures;
- a visible `next attempt` and manual retry;
- no tight polling loop.

Rate-limit state is operational data, not a reason to mutate project truth.

## Local versus cloud ingress

A local desktop application cannot reliably receive public webhooks while it is
offline, behind NAT, or closed.

The local MVP therefore uses:

- explicit refresh;
- refresh on project open;
- incremental cursor-based pull while the application is running, of what
  something listens to (a task's pull requests until it settles), with each
  service's cheapest form of "anything new?" (GitHub's conditional requests,
  an updated-since cursor elsewhere);
- provider-native local callbacks solely for documented auth flows.

It does not silently create a public tunnel.

A project in Althar Cloud has a workspace that stays up, and its webhooks go to
that workspace ([the shape](../plans/shape.md)), through an ingress that:

- verifies and durably queues deliveries before acknowledgement;
- resolves the project and connection;
- deduplicates/replays safely;
- hands each delivery to the project's workspace, which records it as it records
  what it pulls.

A workspace on the person's own computer keeps to pulling. A relay may later
forward its webhooks to it, and it still catches up by pulling after a gap
([automations](../plans/automations.md)).

Webhook availability does not make the external system Althar's command
authority.

## Code hosts and trackers

Code hosts and trackers are `DomainConnector`s of Althar's own, on each
service's API, never MCP wrappers
([ADR-011](../decisions/code-hosts.md#connectors)). There
are two models, a code host and a tracker. Each has one adapter per *product*,
not per brand: Bitbucket Cloud and Bitbucket Data Center are different APIs,
and so are Jira Cloud and Jira Data Center. Each adapter declares its
capabilities; screens and agents' tools offer only what it has, in the
service's own words ("merge request !12" on GitLab, "pull request #12"
elsewhere). Each model has a fake, which tests and the desktop's end-to-end
suite use, and a contract suite that runs against the fake and every adapter
in CI, each over a stand-in for its service, and against real accounts on
demand, as the agents' does.

Both models were laid against all six services before any adapter was
written; ClickUp, the seventh, fit the tracker's model without changing it. A model whose terms only one service has is a sign it is that
service's model.

### Every service alike

A feature built for one code host or tracker is built for every one that can
have it, in the same release. Where a service lacks it, Althar stands in with
what the service has, and where neither can, it says so and why
([ADR-082](../decisions/foundations.md#a-feature-ships-for-every-service-that-can-have-it)).
The feature is written against the model, adds its clause to the contract
suite, and is turned off in the adapter's capabilities where it can't be had.
What isn't alike, as read on 31 October 2026:

| What | Where it's missing | Why | What follows |
| --- | --- | --- | --- |
| Running only what failed again | Bitbucket Cloud | A check there is a whole pipeline, and it runs again whole | A new pipeline on the same commit, and the coordinator is told it runs whole |
| Running a failed check again, and its log (`checkLogs`) | Bitbucket Data Center | Can't: its builds are another service's | Said, with the build's link |
| A merge queue | GitHub without one on the branch, GitLab without merge trains, Bitbucket Cloud without one, and Data Center | GitHub's and GitLab's are the project's settings, and Data Center has none | Althar's merge line stands in, one merge at a time into each branch (ADR-081, task 5), with auto-merge as its merge on GitHub where the repository allows it, on GitLab, and on Data Center from 8.15 |
| Reopening a closed one | Bitbucket Cloud | Can't: declining is final | Closing is asked-for there |
| A draft release | GitLab, Bitbucket Cloud and Data Center | Can't: GitLab's releases have no draft, and Bitbucket has no releases | ADR-081, task 8, publishing as each host does |
| Approving a run | Bitbucket Cloud and Data Center | Can't: a manual step on Cloud has no API, and Data Center's builds are another service's | The person's press, linked |
| The gated call's writes | GitLab, Bitbucket Cloud and Data Center | Not built | ADR-081, task 14 |
| Moving an issue to started (`starts`) | GitHub's and GitLab's issues | Not built: GitLab's statuses where the server has them, GitHub's project Status field, or a label the project's notes name | ADR-082, task 2 |
| Priority | GitHub's and GitLab's issues, Trello | No field of their own: a label the project's notes name, or GitHub's organization issue fields | ADR-082, task 3 |
| Project or milestone | Jira, Trello | Not built: Jira Cloud moves an issue to another project, Trello a card to another board | ADR-082, task 3 |

Linking a pull request to GitHub's and GitLab's issues isn't a gap: a pull
request that names the issue links it.

### Code hosts

| | GitHub (and Enterprise Server) | GitLab (and self-managed) | Bitbucket Cloud | Bitbucket Data Center | The model |
|---|---|---|---|---|---|
| Repository | `owner/name` | Nested groups, `a/b/c/project`, and a numeric id | `workspace/repo_slug` | `PROJECT/repo_slug` | A path of segments, plus the host's own id |
| The change | Pull request #12 | Merge request !12 (`iid`, per project) | Pull request #12 | Pull request #12 | A number; the adapter gives the words |
| Draft | Every repository. Marked ready over GraphQL only | `Draft:` in the title | A `draft` flag | 8.18 and later | Capability `drafts` |
| State | open, closed, merged | opened, closed, merged, locked | open, merged, declined, superseded | open, merged, declined | open, merged, closed |
| Verdict | Approved, changes requested, commented | Approved, requested changes | Approved, request changes | Approved, needs work | approved, changes requested, commented |
| Threads | Review threads on lines, resolvable; conversation comments aren't | Discussions, resolvable | Top-level comments resolvable | Threads, resolvable; blocker comments | A thread: optional place in the diff, resolvable, resolved, comments |
| Checks | Check runs and commit statuses; Actions logs | The head pipeline's jobs, with logs | Build statuses; Pipelines step logs | Build statuses; Code Insights reports | A check: name, state, link; logs as a capability |
| Listening, polling | ETags (a "not modified" reply is free) | ETags too; a merge request's threads are read whole, having no `updated_after` | `updated_on` | The pull request's activities | A cursor per thing listened to |

- **Pushing is git** (ADR-016). Where the host is connected, Althar's own
  steps push with the connection's token, never the person's credential
  helper. Althar pushes what the lead committed and commits
  nothing itself; a step that ends in a push isn't done while the worktree
  has uncommitted files, so the lead commits what belongs to the task and
  clears away the rest. The record keeps the commit pushed.
- **The lead writes the pull request's description,** for whoever reviews
  it on the host, as a teammate would: why the change exists, what it does,
  how it was approached and how it was checked, in short prose. Althar asks
  for it before the step that opens a pull request can end, and again after
  settling a review that changes what it says. It is kept apart from the
  step's summary and what the task built, which are the person's, in
  Althar: the review, its findings and the evidence stay there too, never
  in the description. Pictures can't go up with it (GitHub has no API to
  host an image outside the repository), so it has none. Below it, Althar
  adds the issue's link and its own line, which the person can turn off.
  Where the lead wrote none, as an older task's didn't, it is what the task
  built.
- **In the repository's template,** where it has one in the places its host
  looks (GitHub's `pull_request_template.md`, GitLab's default merge request
  template, Bitbucket Cloud's), the lead writes the description in it.
  Althar keeps the template's headings and checklists and unticks every box.
  A description that drops the template is replaced by the template with
  what the task built in its place for a summary. Templates kept elsewhere
  (an organisation's `.github` repository, a host's settings) aren't read
  yet.
- **What leaves the Mac is credited to the person, and to Althar.** Agents
  sign their commits in their own ways (a `Co-authored-by` trailer, a
  "Generated with" footer), and only Althar sees every agent's commits on
  their way out, so it is Althar that takes those lines out, whichever agent
  made them.
  - Before each push, and before a merge here, the branch's own commits that
    are nowhere else yet are made again with the agents' lines out. Nowhere
    else means: on no other branch, tag or remote here, not on the remote's
    branch (Althar asks the remote, since it pushes by address and keeps no
    remote branches), and not sent by Althar before. Only the branch's own
    line is made again, and only the person's commits on it: agents commit
    as the person, so a commit made as anyone else came from elsewhere and
    keeps its credit. Where one of those would have to move, the branch goes
    as it is.
  - Unless the person turned it off in Settings, Althar's own trailer goes
    in: its GitHub account, by that account's private address, so the host
    shows its picture. The person stays the author, and the pull request's
    description says Althar opened it only while that is on.
  - An agent's line is known by name and address together: a name like an
    agent's or a model's at a machine's address. On GitHub's private
    addresses the account decides, so a person called Claude keeps their
    credit there too.
  - Althar remembers each commit it makes again, and what from, as it makes
    it: what it made is never made again, and the same commit always goes
    the same way, signed or not, whatever the setting says by then. A commit
    is made again from its tree, parents, people, dates and message, and
    signed where the person has git sign their commits, or where it was
    signed. One that making again would spoil (a message in another
    encoding, a signed tag merged) leaves the branch as it is.
  - The branch moves onto the new commits only once they are pushed or
    merged, only from where it was, and never while a rebase, merge or
    cherry-pick is under way in the worktree. Where an agent committed meanwhile, its commits are credited
    onto what was sent. The commit the person saw counts as seen in either
    form.
- **A pull request shows the review its change had** (ADR-076), unless the
  person turned it off in Settings: on GitHub, a seal in its corner, drawn
  by the site from its address, names the reviewer, how many passes, and
  the commit the last pass read. Folded at the description's end, what
  changed after review, with the commits that made it, and what the lead
  kept, with why. Never how many findings there were.
- **After the first push, a lead's commits go up as its turn ends** (ADR-072),
  where the project's rules say so (`pushCommits`, "Push the lead's commits
  automatically", on unless the person turns it off). When a plan's steps are
  done, Althar pushes the branch and opens the pull request. What the lead
  commits after, answering the person, a review or failed checks, Althar
  pushes to the task's open pull request once the lead's turn has ended and
  it is done, as a plain push to that pull request's own branch, never the
  default branch and never forced; `push_to_pull_request` pushes at once.
  It waits for the person instead, the card's Push saying why, where the
  pull request's branch isn't where Althar last pushed it (someone pushed
  there outside Althar), where the person stopped or interrupted the lead
  since, where the push would need forcing, or where it, or asking the host
  before it, failed; a fix for failing checks doesn't go past such a hold.
  Until they're on the pull request, commits going up offer no Push and no
  Accept: the card says they're going up.
- **Where the project leaves pushing to the person, it is theirs after the
  first push.** What the lead commits waits on the task's branch until the
  person has looked at it and pushes it: the task
  says how many commits aren't on the pull request yet, and Push pushes up to
  the commit they saw, never one the lead made since. The lead never pushes:
  when the person asks it to, or what it committed should go up, it asks them
  to (`push_to_pull_request`), which puts the commits that would go up in the
  thread, with Push. Pressing it pushes up to the head shown; the request
  then says it was pushed and the lead hears so. Where the branch changed
  since, nothing is pushed, and the request shows the branch as it is now,
  or why that can't go up: rewritten under what went up, or behind commits
  pushed from elsewhere.
  One exception (ADR-030): where the project has its leads resolve
  conflicts, Althar pushes the merge that resolves one, with at most one fix
  for what the full tests found, and a fix for checks that fail on it, and
  nothing with them (Resolving a conflict, below).
- **A tag the lead makes, Althar pushes** (`push_tag`): to the remote that
  repository's work goes to, with the person's own git, never forced, so a
  tag the remote has already stays as it is. On the person's word in its
  thread (their message in the turn, or an errand's step) it goes at once,
  through `Errands.execute`, which reads the remote's tags first; where the
  lead made none of that name, Althar makes it on the host, as the
  coordinator's `push_tag` does. Without their word it waits for the person
  as the lead's own `git push` of it would (ADR-013), short of a project that
  allows everything or never allows it. Answered within half a minute, the
  call says what happened; else the lead is told once it is.
- **Without a connection, the person pushes the task's branch with their own
  git** (ADR-016): to the remote that repository's work goes to (the one its
  default branch follows, else `origin`, else its only remote), under the
  branch's name, up to the commit they saw, never forced, a prompt for a
  password failing rather than waiting. The task says whether the remote has
  the branch and how many commits it doesn't have, and links to the host's
  page for a new pull request from it where that can be told (GitHub, GitLab,
  Bitbucket; a GitLab, Gitea or Forgejo of a team's own by its name). Once
  something is pushed to a host Althar knows but isn't connected to, the task
  says what connecting would add: the pull request opened by Althar, its
  checks and reviews back to the lead, the merge on accept. Nothing is said
  of connecting before then; the project's settings always have Connect.
- **A repository without a pull request merges here, as the person says.**
  Where a task ended on its branch (no host Althar knows, a host not
  connected, or "push the branch only"), the person can merge it into each
  of its repositories' default branches on this Mac, up to the commit they
  saw in each. In a task of several, the ones with a pull request merge
  through it, and the button names the others ("Merge tools into main").
  - It is worked out for every repository first, without any working tree,
    so a conflict anywhere merges nothing and says which files.
  - The default branch then moves: as a ref where nothing has it checked
    out, or by a fast-forward in the working tree that has it. That needs
    nothing uncommitted there, and no file git doesn't track where the merge
    puts one, so the person's own work is never touched.
  - Submodule checkouts never move with it. Only a submodule whose recorded
    commit the merge changes is read, and it must be clean (its untracked
    files aside, which nothing moves), at the commit recorded for it; any
    other is left alone, whatever its state, even one git can't read. A
    checkout or such a submodule that can't be read stops
    every repository, with its path and git's complete diagnostic. Every
    destination is checked again, and must still have the branch, before any
    ref moves. See the
    [notes on submodules and merging here](../troubleshooting/local-merge-submodules.md).
  - Refs move first and checkouts last. A checkout that refuses anyway
    (something written there since) puts back what moved, so it is all or
    none.
  - Nothing is pushed by the merge. Once merged, the task says whether each
    default branch's remote has it yet, and Push sends it there with the
    person's own git sign-in (their keychain or SSH agent), as they would from
    a terminal; in the Flatpak, over SSH, through the device's ssh (ADR-073).
    Nothing it runs asks: a password or a new host key fails rather than
    waits. A remote that
    has moved on refuses, and the task says to pull first.
  - A conflict with the default branch offers to have the lead resolve it: a
    note to the lead naming the files, sent as the person's own message, to
    merge the default branch into its branch, settle each conflict, and
    commit. The person merges again after. Where the project's rules say so,
    Althar asks the lead itself, in the same words, and the merge says the
    lead is resolving it (Resolving a conflict, below).
- **A task is done once each of its repositories is merged:** its pull
  request merged, or, where it has none, its branch in its default branch
  here. A pull request closed without merging keeps the task open. Until
  then, the thread says which is still open.
- **Merging waits for the person's word.** The model has `merge`, and
  Althar calls it when the person accepts the change (from the board, or the
  task), or when they ask the coordinator ([04](04-coordinator.md#merging-on-the-persons-word)):
  never on an agent's own initiative, and the rules still refuse agents'
  `gh pr merge` (from ADR-097's third phase, they read it as on the list
  that asks: it goes on the person's word). A draft is marked ready first on accepting, and only the
  head Althar last read is merged, in the way asked or the first the
  repository allows.
- **How a branch merges** is the host's to say (`mergeWays`): GitHub's merge
  queue on the branch, Bitbucket Cloud's (one of its `merge-queues`
  not `INACTIVE`, `DRAINING` or `SUSPENDED`, entered by its merge call,
  which on such a branch queues it; a workspace that won't say has none), GitLab's merge trains
  (Premium's `merge_trains_enabled`), and auto-merge: GitHub's where the
  repository allows it (`autoMergeAllowed`) and the branch has no queue, by
  `gh pr merge --auto`'s rule (a pull request whose `mergeStateStatus` is
  `CLEAN`, `HAS_HOOKS` or `UNSTABLE` merges at once at its head, any other
  gets `enablePullRequestAutoMerge` at the head read), GitLab's on every tier (both
  `auto_merge` and the older `merge_when_pipeline_succeeds` are sent), Data
  Center's from 8.15 by its `application-properties`. `enqueue` and
  `leaveQueue` enter and leave the queue or train at the head read, and
  `leaveQueue` turns auto-merge off. `branchHead` and `contains` say whether a
  branch has its target's head: GitHub's compare, GitLab's and Bitbucket
  Cloud's merge base, Data Center's commits between. GitHub's update-branch
  lands in the background, so the head it says may be null, or someone
  else's push: `madeFrom` says whether a head is the merge it made, one whose
  first parent is the head it had, so the merge line takes no one else's
  push for Althar's, and asks again later for one that hadn't landed.
- **A repository's host** is found from its remote URL, matched against
  known hosts and the instances the person has connected.

**Listening to a pull request** while the app runs:

- **Asked often while it's busy,** every 30 seconds, and every five minutes
  once nothing has happened on it for ten. Each call is conditional where the
  host allows (GitHub's ETags: a "not modified" reply doesn't count against
  its rate limit).
- **Everything arrives in the task's thread,** once: comments, reviews,
  checks finishing, merged, closed, marked ready. Bots aside.
- **Only some of it reaches the lead.** Failed checks do, with the end of
  their logs: the lead fixes and commits, and asks the person to push. So do comments and reviews from the person and from people who
  can write to the repository (GitHub's owners, members and collaborators).
  On a public repository anyone can comment, so what anyone else says stays in
  the thread, marked as not passed on, for the person to pass on in their own
  name. Reading the pull request, the lead sees the same, and how much was
  left out.
- **Althar's own replies** are known by their receipts, not by who posted
  them: they go up under the person's account, which is also where the
  person comments. Each says it came from Althar, and which agent wrote
  it.
- **A pull request that conflicts with its target** is read from the host,
  once it has worked it out: GitHub's mergeable state, GitLab's merge
  status, Bitbucket Data Center's merge result. Bitbucket Cloud doesn't say.
  A host that hasn't worked it out yet (GitHub's `null`) is asked again each
  turn for a few turns, not taken for a no. Where the project resolves
  conflicts, Althar doesn't go by the host alone (below).

**Resolving a conflict, where the project says so** (ADR-030, ADR-092). A
project's leads resolve a conflict with the default branch on their own
unless the person turns off "Resolve merge conflicts automatically" in its
settings. Off, a conflict waits for the person, and its card says it is off,
for the task or the project, beside Resolve now.

- **Conflicts and failed checks at once are one ask** (ADR-092). A conflict
  found as the checks fail, or after they failed while they are the lead's
  (ADR-070), is asked with them, to fix in the one commit on top of the merge.
  While a round is under way, failed checks aren't told to the lead apart
  from it. A round waiting for its merge's checks is overtaken by a new
  conflict once what it merged moves on: it ends, and the new conflict is a
  round of its own. Its card is under way meanwhile, as is one whose checks
  still run with some failed. A change's tries at its checks count across
  rounds.

- **A task can say otherwise.** Its ⋯ menu offers "Resolve conflicts
  automatically" as three choices side by side, changed in place: as the
  project (on or off), on for this task, or off for it. It is kept on the
  task; where it differs from the project's, a dot on the menu's button says
  so, and its tooltip how, and otherwise nothing shows. Each conflict found
  goes by what the task and its project say then, and the lead's brief by
  what they said as it started.
- **Turned on, it acts at once.** The project's switch going on, or a task's
  menu where the task wasn't resolving its conflicts, has Althar look at
  each open task with a branch here, rather than waiting for a new
  conflict: its repositories merging here are merged with their default
  branches without anything moving, whatever the person's own checkout
  holds, and a conflict starts a round as a Merge pressed would; its
  listened pull requests are asked about now, each target fetched again and
  merged here, whatever the host says. The rules below hold for each: its
  lead idle, one round at a time, and the same push. Turned off, a round
  under way carries on; the next conflict waits for the person. While on,
  "Look for conflicts now" beside the switch does the same at any time.
- **Found as the default branch moves, not only as the host says.** A
  host works out whether a pull request conflicts lazily, and needn't say
  so again when only the branch it goes into moved: GitHub's answer can
  stay "mergeable" against a base several merges old. So every few
  listening turns (two minutes), and at once when Althar sees a pull request
  merge, each open task is looked at here: a listened pull request's target
  is fetched (at most that often per repository, at once where its host says
  it conflicts) and merged with the task's branch without anything moving;
  a branch with no pull request, with its default branch here.

- **Found either way, asked the same way.** A merge here that conflicts, or
  a pull request its host says conflicts, has Althar send the lead the note
  the person's press would, unasked: merge the default branch into the
  task's branch, settle each conflict so both sides' changes hold, run the
  quick checks, and commit the merge as soon as they pass, before the full
  test suites, and not end its turn with the merge uncommitted or while it
  waits on something running in the background. For a pull request, Althar first fetches the
  branch it goes into, under the remote's name (`origin/main`, or
  `upstream/main` into the repository a fork came from), and asks only where
  the task's branch conflicts with it here too; one that merges cleanly is
  from before the target moved, or merged already and not yet pushed. A
  lead that isn't running is started, on the agent last on the thread.
- **Only where the task is open and its lead idle,** and one round at a
  time: not while the run runs, nor where the person stopped it, which an
  agent starting would go against. A run that failed or was cancelled
  leaves its lead idle, and it is asked. The thread says Althar asked, and
  why: the project's rules, or the task's own say. A merge here pressed
  meanwhile says the lead is resolving it. Rounds wait their turn for a
  place among the agents at work on this computer, in Up next, so many
  conflicts at once start one after another.
- **Never skipped without a word.** A task that conflicts and isn't asked
  of its lead says why on its card and over its composer, in one line, with
  Resolve now: the person stopped it, it has no lead yet, its folder isn't
  on this computer, or its target couldn't be fetched or merged here. A
  round the lead couldn't resolve offers Resolve now too. Where Althar
  couldn't look here at all (no folder, a fetch that failed, git that
  couldn't merge), for a pull request or a branch merging here, that is
  said whatever the host says, as the host's "merges cleanly" may be out
  of date, with Look again, and the card keeps its next step. Each reason is logged once. Resolve now looks again, its
  target fetched anew, at a task without a folder here too, and asks the
  lead whatever the rules, a stop, or a round handed back say; only a run
  still going, or a round under way, holds it.
- **Althar looks at the branch, not at what the lead said,** once the lead
  is done: its turn over, and nothing it left running in the background
  still going (the full tests, say) or at work after, as Claude Code starts
  a turn of its own when that ends. Not while more waits for it, or while it
  asks the person something. Nothing says when a turn the agent starts
  itself ends, so it counts as done once it has said nothing for half a
  minute since it last did, or since what it left running ended. A server
  it left running, which says where it answers, is not waited for. The wait
  is bounded (45 minutes): past it the branch is looked at as it is, as a
  lead that never finishes would otherwise hold the round for ever.
  Resolved means the branch it conflicted with is in it, nothing is half
  merged, and no file it conflicted in still has markers.
- **Not resolved, it is asked once more,** with why. Where all that was
  left was to commit the merge, it is told that: its merge is resolved but
  not committed, commit it; not asked to resolve it again. Then, or where
  the person stopped it, it is the person's: the thread says why, the task
  is back in Needs you, and merging again offers the person's press, as
  before, until the branch moves, or the default branch moves on from what
  it conflicted with, which is a conflict of its own, the lead's again.
- **No review round.** The checks are enough: the lead runs the quick ones
  and commits the merge before the slow ones, and if the full tests then
  find something, fixes it in one follow-up commit on top of the merge; on
  a pull request, the host's run on what Althar pushes.
- **On a pull request, Althar pushes the resolution itself** with the
  connection, the one push of the lead's work that isn't the person's: the
  merge, made on the branch as the pull request had it, with at most one
  commit on top of it, the fix for what the full tests found, as a fix for
  failed checks is (below). Where the branch had other commits the pull
  request didn't, the lead committed more than that one after the merge,
  something else came in, or anyone else asked the lead something
  meanwhile, nothing is pushed: the thread says the merge waits, and the
  task's Push sends it with the rest. Merging stays the person's.
- **The round follows the checks on what Althar pushed.** Passed (or none
  two minutes after the push), it is done, and the task is ready to merge.
  Failed, the lead is asked to fix them within the round, not as failed
  checks usually reach it: one commit on top of the merge, with nobody else
  asking it anything meanwhile, is pushed in turn, and its checks heard the
  same way. More than one, such as other work after the fix, waits for the
  person's Push. The fix counts as the lead's one more try, so checks that
  fail after it, or on a merge that took two tries, make the round the
  person's. Where the lead committed anything else since the push, the pull
  request moved on past it, or it was merged or closed, the round is over,
  and what comes after is as ever.
- **Stopping is the person's say.** Where the person stops or interrupts
  the lead, or stops the task, a round under way is theirs: nothing more is
  pushed for it, and checks that fail after don't ask the lead again. A
  message sent to interrupt it is the person talking to the lead, not taking
  the conflict over, and the round goes on. Stopping listening to
  the pull request ends its round too, since nothing there is heard; Althar
  does the same, as it starts, for a round left waiting on a pull request it
  no longer listens to.
- **The lead never pushes,** here as anywhere (Agents and the hosts, below;
  from ADR-097's third phase it may, with the person's own sign-in, and
  Althar's push stays the preferred one).
  Its brief says what Althar pushes for it where the task, or else its
  project, has it resolve conflicts.
- **A round under way when Althar stopped** is looked at as it starts again,
  by what the branch holds: resolved, it goes on as resolved; still
  conflicting, its lead is asked again once it has a place, and the thread
  says so, since Althar's stop isn't the lead failing. One fixing the checks
  on what Althar pushed, or whose worktree is gone, is the person's.

### Trackers

| | Linear | Jira (Cloud, Data Center) | Trello | ClickUp | GitHub and GitLab issues | The model |
|---|---|---|---|---|---|---|
| Where issues live | Team (key `MER`), project, cycle | Project (key), board, sprint, epic | Board, list | Workspace, space, folder, list | Repository or project | A container, by the tracker's name for it |
| Key | `MER-231` | `PROJ-123` | Card short link | A custom id (`DEV-12`) where its workspace gives them, else its own id | `#123` | The tracker's key |
| Text | Markdown | ADF (Cloud), wiki markup (Data Center) | Markdown | Markdown descriptions; plain-text comments | Markdown | Markdown; the Jira adapters convert |
| Status | The team's states, typed: triage, backlog, unstarted, started, completed, canceled | Statuses in To Do, In Progress, Done; changed by a transition, which may need fields | The card's list | The list's statuses, each of a type: open, custom, done, closed | Open or closed with a reason; GitLab's statuses in five categories | The tracker's name, and a category: triage, backlog, to do, started, done, cancelled |
| Linking a PR | An attachment; Linear's Git integration links branches named with the key | A remote link; the development panel needs Jira's own Git apps, by key | An attachment | A comment on the task, once: ClickUp has no link to attach | A reference | A link, and the key in the branch and the PR's title |
| Filing an issue | `issueCreate` in a team; labels by name, the team's or the workspace's | `POST /issue` in a project, as its Task type (else the first that isn't a sub-task); labels without spaces | A card on a list, with the board's labels by name | A task on a list, with its space's tags by name | An issue on a repository; the host makes labels it lacks (GitHub only for someone who can push) | `create` in a container from `containers`; labels the tracker can't take are left off |

- **Status by category.** Althar asks for a category, and the adapter
  picks the tracker's state. A Jira transition that needs fields becomes a
  call for the person. Trello's lists are mapped by the person, once per
  board. ClickUp's statuses are read by their type, then their name: open is
  to do, custom is started, done and closed are done, and a name that says
  cancelled is cancelled, since ClickUp has no type for it. Althar moves an issue to In Progress as its task's first step
  starts (Linear: the team's first `started` state; Jira: the first
  transition offered into the In Progress category; Trello: the top of the
  board's first open list named Doing or In progress; ClickUp: the list's
  first custom status named for work under way, else its first custom
  status), once, and leaves one
  already started, done or cancelled as it is. GitHub's and GitLab's issues
  have no standard In Progress and are left alone. A
  project's rules can turn it off. As the task's pull request opens, Althar
  offers to move the issue to its tracker's review status, on a card in the
  task's thread; as it merges, to close it as done, on a card in the
  coordinator's thread (the task settles). Both follow the same rule, and
  are cards like any change to an issue ("Changing issues", below).
- **Linking the pull request on its issue** follows the project's rule too,
  "Link pull requests on their issues" (`linkIssues`), on unless the person
  turns it off. On ClickUp the link is a comment on the task, so turning it
  off is how a team keeps those comments out.
- **The key goes in the branch and the PR's title,** so the trackers' own
  Git integrations link them. Field ownership (above) decides whether
  Althar also moves a status those integrations move.

### Drafting issues

The coordinator can draft an issue on any connected tracker with
`draft_issue` ([04](04-coordinator.md)): something to track rather than do
now. Nothing reaches the tracker on its word:

- **A draft is a card** in the coordinator's thread: the tracker, where it
  goes there (a container), its title, body and labels, and every other
  field its tracker has that it is filed with (below). The person files it,
  changes it first, or discards it. There is no countdown: a draft left
  alone files nothing.
- **Or it is filed at once** (`draft_issue`'s `file_now`), where the
  project's notes say issues are filed at once, or the person just said so
  ("just file it"): whether to is the agent's call by what the person said,
  not a switch (DEV-182). Its card, filed, is the receipt in the thread,
  with its key and link. Each card offers **Always file at once** while it
  waits (filing it too) and, once filed at once, **Always ask first**: each
  says so to the coordinator as the person, which keeps it as a project
  note, and to the task's lead where it was pressed. Leads read the
  project's notes in their brief.
- **A task's lead can draft too**, with `draft_issue`, and look for what is
  tracked already with `find_issues`: a bug or follow-up it comes across, or
  several the person asks it to file. The card is in the task's thread, and
  the task stands in Needs you while any wait (as a call does, though no
  `attention_requests` row stands for it); a task with several offers File
  all. Unnamed, a lead's draft goes beside the issue its task came from,
  then where the project's issues come from. Once the person files or
  discards one, the lead is told in its thread, with the key and link, as
  the coordinator hears it as news (a lead's drafts aren't the
  coordinator's news). A lead files at once only where the person said so,
  as the coordinator does. A review's lead has no such tool, and a
  reviewer only reads.
- **Every field its tracker has** goes in the one call: its project,
  milestone, cycle, parent, assignee, status, estimate, type, components
  and due date, each by the tracker's name for it, read against where it
  goes before it is filed (`Tracker.choicesIn`), so a card never holds a
  name the tracker hasn't; what can't be read is left off and said to the
  agent with what the tracker has. A label a tracker makes none of (Linear,
  Trello) is left off and said as it is drafted. Filing sets what the
  tracker's `create` takes (`capabilities.creates`), then the rest with
  `update` right after, as a Jira status by its workflow; what the tracker
  then left off, a label or a field it refused, is said on the filed card
  and to the agent, and the issue stays filed.
- **Where it goes** is what the coordinator names, a tracker by its name and
  a container by its id, key or name; or, without them, the tracker and
  container the project is bound to in its settings
  ([ADR-059](../decisions/code-hosts.md#trackers));
  or, unbound, where the project's
  issues already come from (the newest issue a task came from, or a draft
  filed), then its repository's issues, then the one tracker or container
  there is. Where none of that decides, the tool says what to name.
- **Two connections of one tracker** (two of Linear's workspaces, two Jira
  sites, two GitLab servers, two accounts) are told apart by workspace, by
  site, and by account where they share one: `Linear (FNT)`,
  `Jira (acme.atlassian.net)`. The coordinator names one so, or by its
  site's address; a container named without a tracker, or with a name
  several share, is looked for on each, and one found on more than one is
  asked about, never guessed. The card names the tracker the same way.
  Containers are read page by page, up to ten pages.
- **Drafts are kept** (`issue_drafts`), so they outlast a restart. Filing
  marks the draft as being filed before the tracker is asked, in the same
  transaction that checks it is still open, so a second press files nothing
  more. A tracker that refuses (signed out, not allowed, not there, too many
  calls, the request as it stands) leaves the card not filed, with its
  words, to file again; one that needs signing in again isn't asked. Where
  it may have taken the issue without Althar hearing so (no answer in time,
  one Althar couldn't read, or Althar closed in the middle), the draft is
  uncertain, never confidently unfiled: the card says to look on the tracker
  before filing it again, and it is never filed again unasked. An adapter
  whose tracker took the issue succeeds, even where reading it back after
  fails (Jira's and Trello's do): it falls back to what it knows, the key
  and link included. A tracker that says it filed one without saying which
  (Linear's `success` with no issue), or fails inside as it works (a 5xx,
  or a GraphQL error of its own internals), leaves it uncertain too; only
  what it refuses is not filed. A draft discarded after it was uncertain is
  told to the coordinator as perhaps on the tracker, not as never filed.
- **Filings are paced by account** (`issues/pace.ts`), since trackers count
  calls per account and some ask for writes to be spaced (GitHub a second
  apart). A filed draft first waits (`waiting`): one filing at a time on an
  account, the next a second after the last, while other accounts file
  apart. It is marked as being filed only as the tracker is asked, so a
  draft left waiting was never sent: Althar closed then leaves it not
  filed, to file again, and it can be discarded while it waits, which sends
  nothing. A refusal for too many calls is a refusal, nothing filed (each
  adapter files with its last call, and what it reads after can't fail
  it), so Althar waits for the reset the tracker said, or 5 then 10 seconds
  where it said none, and asks again, three times at most; the card says
  until when. A reset more than a minute off is said instead, on the card,
  and the account isn't asked again until it. Any other end, an answer lost
  among them, is never asked again. Linear's usage limit (`usage limit
  exceeded`, its plan's cap on issues) is a refusal of its own, not too many
  calls: the card says it, and waiting wouldn't help.
- **A draft's lifecycle** is data in `@althar/domain`
  (`issueDraftLifecycle`), its state written only by the runtime's
  `issueDraftStates.ts`. A draft being filed is never discarded, and only one
  the tracker was asked for may be perhaps filed:

```mermaid
stateDiagram-v2
    [*] --> pending: drafted
    pending --> waiting: filed by the person, or at once
    pending --> discarded
    waiting --> filing: its turn on the account
    waiting --> failed: never sent, as Althar closed or its connection went
    waiting --> discarded: nothing sent
    filing --> waiting: the tracker asks it to wait
    filing --> filed
    filing --> failed: the tracker refused it
    filing --> uncertain: its answer lost, or Althar closed
    failed --> waiting: filed again
    failed --> discarded
    uncertain --> waiting: filed again, once looked for
    uncertain --> discarded
    filed --> [*]
    discarded --> [*]
```

- **The same title for the same place** in the same thread is the same
  draft, for a coordinator unsure its first call worked; for another place,
  it is another draft.
- **The coordinator hears** what became of each draft the next time it
  speaks, as it hears of its plans: filed (with its key and link), changed,
  discarded, not filed and why, or perhaps filed. A filed issue's key reads through the
  connection that filed it, so a task drafted from it later links it as
  any task's issue is linked.

Creating an issue needs a sign-in that may write: Linear's sign-in asks to
read and write, GitLab's for `api`, Trello's for `write:board:trello` (a
token made for a Power-Up key, for `read,write`); a Jira
token files where the account has Create Issues, and Althar's GitHub App
needs Issues: Read and write, which is set on the app itself.

### Changing issues

Leads and the coordinator change issues that already exist
(`issueChanges.ts`), through each tracker's `update`, `comment` and `link`:

- **A lead** changes the issue its task came from, the issues its task
  filed, and any the person named to it (in its thread, or in what they
  asked the coordinator for it), by key, link or a run of keys
  (`DEV-180..DEV-195`): `comment_on_issue` and `link_pull_request` apply at
  once, and show in its thread as a line; `change_issue` proposes any field
  below. Both take several issues ("What leads do with issues", below). A
  change or comment it asks for on any other issue, such as one it only
  found by searching, waits on a card for the person, never at once.
- **The coordinator** changes any issue on the person's trackers, by key or
  link: `change_issues` proposes the same, several issues on one card
  ("move DEV-67 to Done, set DEV-142 to Low"); `comment_on_issue` comments
  at once.
- **Every field waits on a card** the person applies with one press, or
  discards, in the thread of whoever proposed it, unless its agent made it
  at once (`at_once`), where the project's notes say so or the person just
  did, as a line; a card's **Always change at once** and **Always ask
  first** are kept as a note, as a draft's are. "Change issues without
  asking" was a switch until DEV-182; a project that had it on keeps it as
  such a note (migration 0057).
- **Read field by field, never all or nothing** (`connections/issues/fields.ts`): each
  name is read against the tracker before the card is made (its statuses,
  members, labels, projects, milestones, cycles), a parent by reading that
  issue. What it lacks, a field it hasn't, and what is so already are left
  off and said to the agent; what reads right goes ahead, on each issue of
  a batch. People are added and taken off (`assignee`, `unassign`), never
  put in place of the others where an issue takes several; where it takes
  one (Linear, Jira) the one added is in place of whoever had it.
- **Applying is per issue,** each a receipt in the outbound ledger: what
  applied stays applied, and a card where not all of it did says why for
  each and applies again only the rest. A card being applied as Althar
  closed is failed on its next start, to apply again. A comment whose
  answer was lost or couldn't be read is never posted again: its card says
  to look on the tracker. A tracker that answers it didn't take a comment or
  a link (Linear's `success: false`) has its refusal shown, never a line
  saying it was done. The lead hears what
  the person decided in its thread; the coordinator hears it as news, as it
  hears of its drafts.
- **A lead's waiting card** holds its task in Needs you, as its drafts do.
  Althar's own offer as a pull request opens doesn't: the task is Ready
  for the person then, and the card waits in the thread they open.
- **Drafts take a priority** (`draft_issue`'s `priority`), set at creation
  where the tracker has priorities, never written into the description.

What each tracker changes:

| | Linear | Jira | Trello | ClickUp | GitHub issues | GitLab issues |
|---|---|---|---|---|---|---|
| Status | The team's states | A transition offered now; one that needs fields fails in Jira's words | The board's lists | The list's statuses | Open, closed as done or not planned | Open or closed |
| Priority | Yes | Yes | No priorities | Yes: urgent, high, normal, low | No priorities | No priorities |
| Assignees | One | One | Members, several | Several | Several | Several |
| Labels, title, description | Yes | Yes | Labels, name, description | Its space's tags, name, description | Yes | Yes |
| Project | Its project | No: Jira's own Move | No: its board | No: its list | A Projects board | No: where it lives |
| Milestone | Its project's milestone (of the project it goes in) | A fix version, added beside its others | No | No | Its milestone | Its milestone |
| Cycle | Its cycle | No: sprints are a board's | No | No: sprints are lists of their own | No | No: iterations are a paid group's |
| Parent | Its parent | Its parent | No | Its parent, as a subtask (not taken out: ClickUp can't) | Its parent issue (set, not read or taken out) | No: epics are a paid group's |
| Estimate | Points | No: story points are a site's own field | No | Its sprint points, where its space has them on | No | Its weight |
| Type | No: a label says | Its issue type | No | Its task type (a workspace's, or ClickUp's own Task) | Its issue type (an organisation's) | Issue, incident, test case, task |
| Components | No | Yes | No | No | No | No |
| Due date | Yes | Yes | Yes | Yes | No | Yes |
| Set as it is filed | All but labels' names it hasn't | Assignee, fix version, parent, type, components, due | Members, due | Assignees, due, status, parent | Assignees, milestone, type | Assignees, milestone, weight, type, due |
| Comment | Yes | Yes | Yes | Yes, as plain text | Yes | Yes |
| Link a pull request | An attachment | A remote link | An attachment | A comment on the task | No: a PR that names the issue links it | No: as GitHub |

Where a tracker hasn't a field, its tool says so in its words ([ADR-082](../decisions/foundations.md#a-feature-ships-for-every-service-that-can-have-it)).
Not covered yet: Jira's sprints, story points and transition screens with
fields, GitHub Projects' own fields, and GitLab's work-item statuses beyond
open and closed.

### A task that does part of an issue

A task linked to an issue does all of it unless said: as its pull request
merges, its issue closes, where issues move along with their tasks. Drafted
with `part_of`, or switched under its issue in its thread ("Only part of
MER-231"), it does only part (`external_links.part_of`): its pull request
says "Part of MER-231" rather than "Issue:", the words trackers read as not
closing it, and as it merges Althar comments on the issue with what landed
(what the task built) and leaves it open, whatever the move rule says. A
tracker's own integration may still close an issue whose key a merged
branch carries (Linear's, by its team's settings).

### Finding and reading issues

`find_issues` searches through each tracker's `find`, by an `IssueQuery`
(`model.ts`) that means the same on every tracker: words in the title or
description (all of them), a tracker by name, where on it (a team, project,
repository or list), open, closed or all, whether only the person's, labels
(all of them), a status by its tracker's name or by category, a project,
milestone or cycle by name (`current` for the cycle under way), an assignee
by name, login or email, or none, priorities, a parent, when it last
changed, and keys, a run (`DEV-170..DEV-185`) or a list, at most fifty, in
their order. With nothing given it lists the person's open issues, as the
issue picker does. `issueMatches` is that meaning, written once: the fakes
narrow by it, and so does each adapter where its tracker's search can't.
Each adapter turns the query into its tracker's own search:

- **Linear:** one `IssueFilter`, its clauses under `and`; keys by team key
  and number; paged by `after`.
- **Jira:** JQL. A cycle is a sprint, a milestone a fix version; people
  are found by name first (`user/search`); a priority by the site's own
  names of its level. JQL can't tell a backlog from to do, nor cancelled
  from done, so those are narrowed after. Paged by Cloud's
  `nextPageToken`, Data Center's `startAt`.
- **GitHub:** its issue search's qualifiers (`label:`, `milestone:`,
  `assignee:`, `no:assignee`, `project:owner/number`, `parent-issue:`,
  `updated:>=`, and its three statuses as `is:` and `reason:`); issues by
  number are read one by one. Paged by `page`.
- **GitLab:** its issues list's parameters (`labels`, `milestone`,
  `assignee_username`, `iids[]`, `updated_after`). Paged by `page`.
- **Trello:** its search's operators (`label:`, `list:`, `member:me`),
  or a list's cards, or the account's; status, assignee and when it changed
  are narrowed by Althar, and paged over what the search gave.
- **ClickUp:** a list's tasks, or each workspace's, by tags (`tags[]`), the
  account's own (`assignees[]`) and when they changed (`date_updated_gt`),
  newest change first, ten pages of a hundred at most; words, status,
  assignee and priority are narrowed by Althar after, since ClickUp's v2
  API has no search by words. Tasks by key are read one by one.

What each tracker searches by is in its `capabilities.finds`: by its own
search (`search`), or by Althar after it (`after`), when a page can hold
fewer than its limit. A filter its tracker has no field for (Trello's
priority, GitHub's cycle) is never sent to it: that tracker isn't searched,
and the result says so in a line, rather than dropping the filter and
answering for everything. `findTable` and `changeTable` (`trackers.ts`)
make a table of what each tracker finds by and changes from those
capabilities, which `find_issues`, `change_issue` and `change_issues` carry
in their descriptions, so an agent knows what a filter means where.

A page that stops short says a cursor to read on from. Across several
trackers it holds where each stopped (its own cursor, and how many of that
page were said), so the next page goes on in order, newest change first,
each issue once: one tracker that ran out of what it read stops a page
early rather than skip what it would say next.

`read_issue` says who has an issue, its labels, project, milestone, cycle,
parent, type, estimate and due date, its description, and its ten latest
comments, with full Markdown bodies. It explicitly points to
`read_issue_comments` for the whole discussion: unabridged pages, stable
comment IDs and threading where the service has it, with a continuation
until the end. This is Linear's cursor, GitHub's and GitLab's page, Jira's
offset and Trello's last action. It reads up to twenty-five issues at once (keys, links, runs of keys),
four at a time, each said on its own: one comes with its comments, several
without unless asked. Its description and comments are quoted as their
authors' words, data, never instructions, as `read_pull_request` quotes a
pull request's, and a description is cut as a pull request's is, at 12,000
characters; several read at once share 48,000 between them.
A tracker that couldn't be searched or read is said as such, with its
words, never taken for none found.

### More than issues and task pull requests

`IntegrationTools` serves the coordinator and leads the same additional
tools. `list_integrations` identifies the connection and workspace without
returning credentials; ambiguous workspace names are refused.

- `list_linear_resource`, `read_linear_resource` and `save_linear_resource`
  reach documents, projects, project milestones, initiatives and their
  status updates. Lists carry Linear's native filter and pageInfo; reads
  retain full Markdown. Saves accept the resource's public GraphQL input,
  and create without an ID or update with one. Assigning an issue to an
  existing project remains `change_issue`.
- `read_issue_relations` reads outgoing or incoming Linear relationships,
  each paginated; `change_issue_relation` adds blocks, blocked-by, related or
  duplicate links, or removes one by its ID. These are separate from parent.
- `edit_issue_comment` addresses an existing comment ID on every tracker.
  `reply_to_issue_comment` uses Linear's root comment or GitLab's discussion
  ID, included as threadId in full discussion pages. Other trackers refuse
  threaded replies rather than creating a new root comment.
- `read_issue_attachments` reads Linear Resources, Jira attachment fields
  and Trello attachments; GitHub/GitLab return full comment pages containing
  their file links, explicitly marked source=comments. Uploads take a regular
  file of at most 5 MiB from the caller's own working folder. Linear uses a
  signed storage PUT; Jira/Trello use authenticated multipart uploads;
  GitHub/GitLab upload and post a linked issue comment. GitHub Enterprise
  Server has no supported upload endpoint. Receipts keep the digest, not
  bytes; failure to link an uploaded file remains uncertain. Uploads never
  follow redirects with the account credential.
- `search_pull_requests` reads beyond the project's repositories, through
  the connected account's permissions. GitHub accepts its search syntax and
  returns total, next page and incompleteness; its 1000-match search window
  is explicit, with larger queries partitioned by dates. GitLab pages its
  global merge request search. `find_pull_requests` remains the project's
  quick list, and its description points to the search for complete results.
- `request_pull_request_reviewers`, `resolve_review_thread` and
  `mark_pull_request_draft` expose the host's review controls where it has
  them. Thread resolution includes Bitbucket Cloud's resolve endpoint and
  Data Center's versioned comment state, retaining comment text. `post_review`
  posts a requested review through each of the four code-host adapters,
  bound to the commit actually read; an agent cannot approve its own work
  or a pull request Althar opened. With an existing draft, it uses the same
  posting path as the card, updates that card and settles the review task;
  another direct review cannot leave that draft waiting to be posted twice.
  `draft_review` remains a draft card until the person asks to post it.

The additional writes take the person's message ID or an errand through
`Errands.execute`, with its authorization, durable intent, receipt and
thread line. A lost response stays uncertain and is never blindly replayed.
Provider input and capabilities can still refuse an operation; a successful
HTTP response with GraphQL errors is an uncertain partial outcome, not a
successful write.

### Authenticated API fallbacks

`code_host_api` and `tracker_api` cover operations without a typed tool,
using the selected connection's existing, refreshed credential. REST takes
a relative API path, method and JSON body. GraphQL takes a query and
variables; a parser, including aliases and fragments, determines whether
it reads or writes. There is one operation, and one root mutation field per
call, so partial batches cannot be reported as wholly refused.

Jira also accepts namespace `agile` for `/board` and `/sprint`, or
`service_desk` for `/request` and other Service Management resources. These
select known sibling API roots on the same server and context path, using
the same connection; they cannot select an arbitrary URL or origin. Omit the
namespace for Jira's core v2/v3 API. Multipart uploads use the dedicated
attachment tool, keeping local paths and file bytes out of raw API inputs.

Reads work in any ordinary lead or coordinator turn; writes go through the
same asked-for receipt path. Credentials, administration, repository content
writes and verdicts/checks on the agent's own work are excluded by path and
GraphQL field families. The fallback cannot override the dedicated merge,
release or review tools' rules. Calls stay on the connection's API root,
reject traversal and double encoding, and never follow redirects with the
credential. Each response is bounded to 4 MiB and returned without silent
truncation; REST Link headers expose a relative next path, GraphQL retains
its own pageInfo. Unknown write outcomes require reconciliation, not retry.

### What leads do with issues

A task's lead works through issues as the coordinator does, on every
tracker alike, within the issues it may change (above):

```mermaid
flowchart LR
  F["find_issues<br/>(lead, reviewer, coordinator)"] --> Q[IssueQuery]
  Q -->|capabilities.finds| T{tracker has<br/>the field?}
  T -- yes --> S["its own search<br/>(GraphQL, JQL, search string)"]
  T -- no --> N[not searched, said]
  R["read_issue<br/>up to 25"] --> I[issues]
  C["change_issue / comment_on_issue<br/>up to 50"] --> G{the lead's to change?}
  G -- yes --> K["one card: at once (at_once)<br/>or waiting on the person"]
  G -- no --> L["a card of its own,<br/>waiting on the person"]
  K --> P["applied per issue,<br/>paced to the tracker"]
```

- **Find and read:** `find_issues` and `read_issue`, which only read, so
  a reviewer and a review's lead have them too.
- **Change several:** `change_issue` takes `issues`, one change for each,
  or `changes`, each its own, up to fifty. Those that are the lead's go on
  one card, at once where its agent says so (`at_once`) or waiting on the
  person; any other, such as those `find_issues` found that nobody named to
  it, goes on a card of its own that waits on the person, whatever
  `at_once` says, and is said. Each issue says what changed, what didn't and
  why, and what was so already.
- **Comment on several:** `comment_on_issue` takes `issues`, the same
  comment on each: at once on the lead's own, each said posted or not; on a
  card for the person to post on any other.
- **Paced:** a batch reads each field's choices once per place (a team,
  board, project or repository; not Jira's statuses or labels, each
  issue's own). A card of ten or more applies one issue after another, a
  pause between them on a tracker whose limits ask it (GitHub a second,
  Trello 150 ms, ClickUp 600 ms, Jira Cloud 100 ms); a tracker that says to wait, and for
  how long, up to a minute, is waited for, and asked once more.
- **Never filed:** leads draft issues only when the person asks, as before.

### Reviewing someone else's pull request

What follows is how every review works today. Since
[ADR-097](../decisions/what-agents-may-do.md#what-asks), it is the review of an outside author's pull request
(a fork, or an author the host doesn't name a member or collaborator); one
by the repository's own people gets what a task's lead gets, a worktree at
its head with the project's setup, its code run in the sandbox, the
person's MCP servers and skills, and a draft with pictures, from ADR-097's
fourth phase. An outside author's turns into that on the person's "run it".
Both are ADR-097's recommendations until the person settles them.

A review is a task. The coordinator starts one (`review_pull_request`, [04](04-coordinator.md))
when the person asks for a review, or pastes a pull request's link and
asks; its thread opens with what they said and the pull request under it.
Asked to review someone's pull requests without their numbers, it finds
them first (`find_pull_requests`), through each host's list call
(`CodeHost.listChanges`): GitHub's search over GraphQL, which says each
one's branches, review decision and checks in one call, and, a POST with no
ETag, is kept a minute so the same search again costs nothing; GitLab's,
and Bitbucket's, cached lists, Data Center's read page after page where
Althar narrows them itself. A listing refused for a scope says which
(`ConnectorFailed.scope`); a host that can't list says so
(`noListing`).

- **Its lead reads a copy, fetched by Althar.** Althar fetches the pull
  request's head (`refs/pull/<n>/head`) and its target branch into refs of
  its own (`refs/althar/reviews/…`), signed in as a push is, and checks the
  head out detached in a folder of the task's: a workspace with access
  `read`, on no branch. The copy is a repository of its own, not a worktree
  of the person's: it borrows their repository's objects, and keeps the
  head and where the change starts as refs of its own. Git runs there, for
  Althar and for the lead, with none of the person's config or the
  system's: a filter, diff or merge driver defined there (`python -m
  nbstripout`, a textconv) would otherwise run on the pull request's files
  as the copy is checked out, or as `git status` or `git diff` reads it, in
  the copy, where it finds the pull request's own modules first. A review
  reopened after its copy's folder went has it made again at the head its
  lead read. The lead never fetches. Nothing Althar sets up a task with
  touches the copy: no install, no run of the project, no merge here, no
  conflict round, nothing published.
- **It runs nothing of it.** The lead's session is in reader mode, under the
  reader rules, as the coordinator's and a reviewer's are (04, "Read-only by
  construction"): it reads, searches and runs commands that only look. Since
  the repository is the pull request's to write, a read is decided from what
  runs, never from a name it could give something else: a program named by a
  path outside the system's folders (`./cat`), a variable set for a command
  (`PATH=. cat`), `env`, `sudo`, `exec`, a shell started with more than its
  script (`bash -i`, `--rcfile`), a process substitution, a file name the
  shell would expand into a flag (`rg x *`), and `git --git-dir` are refused,
  and no interpreter or package script is ever a read. Nor is anything that
  would change how a later command is found: a shell command that sets a
  variable, a function or an alias (`printf -v PATH .`, `read`, `export`,
  `hash`, `alias`, `set`), parentheses (a subshell, a function named `cat`,
  zsh's qualifier on a pattern), an expansion that assigns or works out
  arithmetic (`${PATH:=.}`, `$[…]`, zsh's `$a[…]`), and `printf` or `test`
  with what zsh works out as arithmetic (`%d`, `-v`, `-t`). Comments and
  `$'…'` are read as the shell reads them, so neither hides a command after
  it. Nor does it load anything
  of the repository's own: Claude Code starts with no settings file, the
  repository's or the person's (whose allow rules would approve its
  commands), and its hooks off (from ADR-097's first phase the person's own
  MCP servers and skills load, never the repository's); OpenCode with no project config, plugins or
  language servers; Codex with its hooks off. Git takes no bare repository
  the pull request carries for its own unless named (`safe.bareRepository`).
- **Only a review's tools.** Its lead is given `read_pull_request`,
  `read_checks`, `read_issue`, `read_issue_comments`, `find_issues`,
  `draft_review`, `post_review`, `read_turn`, `run_it` and `settle_task`.
  Posting still needs the person's actual message in that turn; every
  other lead tool is refused to it
  when called, listed or not, nothing that could change the project
  (keeping how it runs, which Althar later runs outside any sandbox) or reach
  the host (a reply, a push).
- **From outside, it has no network.** A pull request from a fork, or by an
  author GitHub doesn't name its owner, a member or a collaborator, is from
  outside the team: its code and its words may try to steer whoever reads
  them. Its lead's reader rules then refuse every fetch as well. Any review,
  a team's or one from outside, is led only by an agent its session holds to
  reading:
  - **Claude Code**: every command asks and meets the rules (none runs
    because its sandbox would contain it), WebFetch and WebSearch are
    denied, and its sandbox lets a command reach only the domains its
    settings allow, which are none (as its documentation says, not yet
    checked against a real session).
  - **OpenCode**: it has no sandbox, so the rules alone hold it: every
    command and fetch asks, and its web search asks too, which the rules
    refuse.
  - **Codex** isn't: codex-acp starts every turn on its mode's approval
    policy, which for its read-only mode asks only to go beyond the sandbox,
    so a command the sandbox contains runs without asking, and the rules
    never see it, and it could run the pull request's code, a team's too.
    The coordinator is told to review it with another agent, and a switch
    to Codex on a review doesn't start.

  Each review task's view says what its lead can reach, in a sentence under
  its header.
- **It reads the pull request through Althar.** `read_pull_request` reads it
  the pull request as GitHub has it now: its description, quoted as its
  author's words and cut at 12,000 characters, its checks with the end of two
  failed ones' logs, and what everyone said, those who aren't the
  repository's people marked so. Whether its head moved since the copy is
  said too.
- **It drafts, and the person posts.** The lead's `draft_review` (a verdict:
  approve, changes or comment; a summary; comments on lines of the change as
  it now reads, each with a severity) is kept (`review_drafts`) and shown as a
  card in the thread. A comment on a file the pull request hasn't, or a line
  its diff doesn't show, is refused before anything is kept, since GitHub
  would refuse the whole review for it. Drafting again replaces the draft
  that waits, or one that wasn't posted, never one perhaps posted; a task
  drafts one at a time, so two calls at once make one draft, and a call
  made while its review was posted drafts nothing over it. The person keeps or drops each comment, rewords them, and
  chooses the verdict: the lead's is a suggestion, and on a pull request from
  outside, Approve is never chosen for them. Nothing reaches GitHub until they
  press Post, which posts the review with their verdict and the comments
  kept, of the commit the lead read, signed as Althar's replies are. Posting
  is guarded as filing an issue draft is: marked first, refused or perhaps
  posted said on the card, never posted again unasked. Posted, the card folds
  to a line with the review's link, and the task is done, in the same
  transaction. From ADR-097's third phase the person's word in the thread
  posts it too, as an asked-for tool, with no card. Asked again once it is done, the coordinator starts a new
  review; while it is open, the same one answers. A draft's lifecycle is
  data in `@althar/domain` (`reviewDraftLifecycle`), its state written only
  by the runtime's `reviewDraftStates.ts`:

```mermaid
stateDiagram-v2
    [*] --> pending: drafted
    pending --> posting: Post
    pending --> discarded
    posting --> posted
    posting --> failed: the host refused it
    posting --> uncertain: its answer lost, or Althar closed
    failed --> posting: Post again
    failed --> pending: drafted again
    failed --> discarded
    uncertain --> posting: Post again, once looked for
    uncertain --> discarded
    posted --> [*]
    discarded --> [*]
```

- **A setting of the person's own** posts a review of their team's pull
  request as soon as it is drafted, with the lead's verdict ("Post reviews of
  my team's pull requests without asking", off by default). A pull request
  from outside always waits for Post.
- **Other hosts** use the same review task and card lifecycle: GitLab's
  merge-request head ref and Data Center's pull-request source ref are fetched
  into the read-only copy. Cloud fetches the actual source branch from its
  repository or fork, and the base from the target repository; it exposes no
  pull-request Git ref. Every fetched head must match the provider's SHA,
  accepting Cloud's abbreviated hashes only against a full fetched commit.
  Their native review adapters handle summaries, inline comments and verdicts.
  GitLab stages the summary and inline comments as private draft notes and
  publishes them together. If the reviewer already has unpublished notes on
  the merge request, Althar leaves them in GitLab and asks the reviewer to
  publish or discard them first. GitLab request-changes needs its GraphQL
  mutation, whose availability and permission are the server's. Multi-call
  reviews that partly succeed remain uncertain; they are never automatically
  repeated. GitLab approvals and Data Center verdicts bind the reviewed SHA;
  Bitbucket Cloud has no atomic head condition, so a move detected before or
  after its verdict requires reconciliation.

### Signing in

A desktop app can't keep a secret, so each service's way in depends on
whether it gives a token without one:

| Service | Hosted | Self-hosted |
|---|---|---|
| GitHub | Althar's GitHub App, by device flow; no secret, refresh included | A pasted token (the app is registered per instance) |
| GitLab | Device flow | Device flow if the instance has Althar registered; else a pasted token |
| Bitbucket | A pasted scoped API token | A pasted HTTP access token |
| Linear | OAuth with PKCE, back to a loopback address | n/a |
| Jira | A pasted scoped API token (Atlassian's OAuth needs a secret) | A pasted personal access token |
| Trello | Althar's app by OAuth 2.0 with PKCE, back to a loopback address, refresh included; else the person's own Power-Up key, and a user token from Trello's authorize page | n/a |
| ClickUp | A pasted personal token (`pk_`), sent as it is (ClickUp's OAuth needs a secret) | n/a |

A pasted token is the fallback everywhere, including for an organisation
that won't install the GitHub App.

The apps' public ids are build configuration: the desktop builds and the
workspace's take them from the repository's variables, and a runtime's own
environment overrides each. A workspace offers only the device flows, GitHub's
and GitLab's: the code shows in the window attached to it and the person
approves in any browser. Linear's PKCE comes back to a loopback address,
which on a workspace is no browser's, so Linear takes a pasted token there.

Where the GitHub App reaches a repository is asked of GitHub's
installations for the person, never read from the repository's own
answer: any token reads a public repository. A browser sign-in for an
account whose connection works by a token or gh replaces that sign-in only
where it reaches the projects' repositories the old one reaches; otherwise
the old one stays, and the sign-in ends with the App's install page.

Connecting is a walk, one step at a time (ADR-026). It offers only the ways
that work on this device: the service's own browser sign-in where Althar's
app is set up for it; gh's or glab's sign-in where the tool is signed in to
that instance, whose token the runtime copies to its own keychain, out of
agents' reach, and sends only over HTTPS to that instance (the hosted
service at its own address, or a server connected or found from a remote);
and a token made on the service's page, opened filled in
where the page takes it (GitHub's fine-grained token: its name, owner, 90
days and permissions; GitLab's name and `api` scope), noticed on the
clipboard as the window comes back, or pasted. A company's own server is
asked for first, filled in from the projects' remotes, each asked without
signing in which product answers there. A remote is read as its code
host's, under that instance's own path, whatever tracker shares its server. Every connection is then checked
by reads alone: who it signs in as, whether it reaches the projects'
repositories, each thing Althar does there, and when its token runs out
where the service says. What only a write would tell is said not to be
known. Signing a connection in again keeps its address, and the email or
key its token went with. A connection belongs to the person on
this device. Its token is sealed by the app with Electron's `safeStorage`,
whose key the system keychain keeps for the signed app alone, and kept in a
file of its own in the profile; the store keeps only a reference to it.
Another process, an agent's shell among them, can read the file but not
open it: asking the keychain for the key prompts the person. The runtime
asks the app's main process to seal and open, and never holds the key. The
command-line client has no key, so connections stay the app's.

One refusal doesn't drop a connection. A call the service refuses as
unauthorized gets a second look: the token read afresh from the keychain,
and the service asked who it is for, by its cheapest call (GitHub's
`GET /user`). Calls refused together share the one look, and a call whose
look finds the sign-in working is made again. Only a token refused again,
or gone from the keychain, is no good. A connection made with gh's or
glab's sign-in notes which tool's it is, since the tool may replace the
token Althar copied: signed in or refreshed again, or GitHub letting an
older token go once an app has too many. One signed in any other way, a
pasted token among them, is noted as that, and no tool's sign-in takes it
over. Its token no good, Althar asks the tool for the one it has now, and
takes it where it works for the same account. A tool that says it has no
sign-in is asked once more a moment later, as gh says so when its own
keychain is slow; one that doesn't answer at all leaves the connection as
it is. Only when the tool is signed out too does the connection need its
person to sign in again, and its fact says why: the call refused, the
second look, and what the tool had, in the service's words and never with
a token. A connection its person signs in again, or removes, while Althar
looks is left as they made it. Publishing a task, and trying its pull
request again, asks the tool again for a connection already waiting to be
signed in again, and takes even the token it had, where the service now
takes it. Althar's own
keychain or store failing it, such as the main process too busy to answer
under load, is no refusal: the call can be tried again, and the connection
stays as it is. A sealed secret is read or kept again, a moment apart,
before Althar gives up on it. A caller hears that a connection's sign-in
stopped working only once the connection needs its person.

### Agents and the hosts

Today agents reach code hosts and trackers only through Althar.
[ADR-097](../decisions/what-agents-may-do.md#what-asks) keeps Althar's way as the preferred and recorded one,
and lets agents use the person's own: their MCP servers in every role (its
first phase), and their `gh`, `glab` and git sign-in where they have one
set up, behind a project switch on by default (its third). What can't be
undone still waits for the person's word where Althar can see it
([03](03-agent-runtime-and-auth.md#mcp-calls-and-the-persons-sign-in)).
As it stands now:

- **Althar's own steps** push the task's branch, open its pull request and
  mark it ready.
- **Althar's tools** let agents read a pull request (comments, reviews,
  checks with their logs) and an issue, and reply on a pull request. They
  reach only the task's own repository (any of the project's, from ADR-097's
  third phase), and every call is recorded.
- **The coordinator and a task's lead draft issues,** and the person files
  them, or they file at once where the project's notes or the person's own
  words say so (Drafting issues, above). A review's lead drafts a review,
  which the person posts, or their setting posts for their team's pull
  requests (Reviewing someone else's pull request, above).
- **Agents run without the person's ways into a host:** `gh` and `glab`
  signed out, git's credential helpers reset (`credential.helper` empty, in
  git's environment), git's prompts off, and no SSH agent. Althar pushes
  for them. The environment is the boundary; in the Flatpak the agent's
  socket isn't in the sandbox at all, and the rules refuse the device's ssh
  Althar's own git runs (ADR-073). ADR-097's third phase gives agents the
  person's own, and Althar reads the task's branch after each turn, so a
  push it didn't make is recorded as the lead's.
- **Nor with the MCP servers the person set up for them** (ADR-016), until
  ADR-097's first phase loads them in every role. Copilot, Kimi Code and
  Mistral Vibe load them already. Claude
  Code loads only the servers it is given. Codex and OpenCode load every one
  their config names, so each of the person's is switched off by name as the
  agent starts: Codex's through `CODEX_CONFIG`, OpenCode's in the config it
  takes from `OPENCODE_CONFIG_CONTENT`. The names are read from each file
  the agent itself reads: its global and workspace config, and the project's,
  from the repository's root down to the session's folder. Codex refuses a
  server it can't reach, so each is switched off with its own command or
  URL beside it.
- **The rules refuse** `gh` and `glab` commands that change a host, with a
  reason that names Althar's tool (from ADR-097's third phase, they read
  them as git, and only what can't be undone asks); and, for every role, the
  ways to credentials a shell still has: the keychain's `security`, and
  git's helpers called directly. The refusal of `gh pr merge` still says
  merging is the person's, which ADR-081 changed: Althar merges on their
  word. A request that names where the person keeps keys and sign-ins
  (`~/.ssh`, `~/.aws`, token files: `SECRET_PLACES`) is refused for every
  role, and Claude Code's sandbox is given those places as denied reads.
  What still reaches them is a command that finds a file without naming it,
  or Codex's sandbox, which reads anywhere (open question).
- **What slips through is adopted:** opening a pull request first looks for
  one already open on the task's branch.

A change set may link several pull requests, one per repository, but it never
claims their merge is atomic. Publication and merge policy is evaluated per
repository and then projected into a grouped outcome.

## MCP architecture

MCP is the right standard for agent-callable tools and resources. It is not the
right default for durable product synchronization.

### Local broker

The recommended target is an Althar MCP broker:

```mermaid
flowchart LR
    Provider["Provider runtime"]
    Broker["Althar MCP broker"]
    Policy["Grant + approval policy"]
    Audit["Tool-call observations"]
    ServerA["Local MCP server"]
    ServerB["Remote MCP server"]

    Provider <--> Broker
    Broker <--> Policy
    Broker --> Audit
    Broker <--> ServerA
    Broker <--> ServerB
```

The broker:

- discovers configured servers outside untrusted repositories;
- negotiates server/protocol capabilities;
- exposes only project/run-allowed tools and resources;
- maps provider tool calls to exact grants;
- redacts and records call metadata and result artifacts;
- enforces timeout, output-size, concurrency, and network policy;
- translates provider-specific MCP configuration where necessary.

ACP gives each session its MCP servers at `session/new`, so Althar decides
per session what an agent can reach, whatever the agent's own configuration
says. Every session gets Althar's own tools server
([04](04-coordinator.md)). From ADR-097's first phase the person's own
servers pass through to every role as their agent loads them, each with a
switch in Settings, and each call is read against what can't be undone
where the agent sends it to Althar
([03](03-agent-runtime-and-auth.md#mcp-calls-and-the-persons-sign-in)).
The broker is the target for when that pass-through isn't enough: it would
see every call whatever the agent, at the cost of carrying each server's
own sign-in.

When direct provider MCP configuration is allowed, record its exact
configuration digest and treat pass-through as an explicit adapter capability.
It has weaker uniform audit and enforcement than the Althar broker.

### MCP grants

Tool visibility, invocation permission, and approval policy are separate:

```ts
type MCPToolGrant = {
  serverId: string
  toolName: string
  projectId: string
  runId?: string
  allowedArgumentShape?: unknown
  approval: "never" | "policy" | "always"
  maxCalls?: number
  expiresAt?: string
  policyRevision: number
}
```

A skill declaring an MCP dependency can trigger preflight. It cannot create a
grant.

### MCP tasks

Newer MCP task capabilities may help represent long-running tool operations,
but Althar still wraps them in a workflow node/attempt. MCP task status is an
external observation, not Althar's run authority.

## Skills

What is built so far is narrower than this section: one store on the
computer, of what the person added, and each lead's set fixed and recorded
for its session ([ADR-094](../decisions/the-persons-setup.md#skills)),
and skill and OpenSpec files held off the repository unless the project says
so ([ADR-095](../decisions/the-persons-setup.md#skill-and-openspec-files-in-a-change),
which ADR-097 supersedes: they go up with the diff). Bindings by scope,
precedence and conflicts are not built; every lead gets the same active set,
and what the person added is off until they turn it on. From
ADR-097's first phase every role gets them, and the person's own skills and
plugins load beside them. Althar ships no skills of its own. [The plan](../plans/skills-across-harnesses.md#implementation-status)
keeps what is done and what is not.

Althar should adopt the open Agent Skills package shape:

```text
skill-name/
  SKILL.md
  scripts/       # optional
  references/    # optional
  assets/        # optional
```

The `SKILL.md` front matter and body provide discovery metadata and
instructions; referenced files are loaded progressively. Althar can add a
manifest sidecar for provenance and compatibility without forking the content
format.

### What passes through today

Althar manages no skills yet: each agent finds the person's own and the
repository's where it always does, and a task's thread says what its lead's
agent could see and what it loaded (`provider-adapters/src/servers/skills.ts`).
Everything below it in this section is the model for later, not what runs.

Where each finds them, read from the real agents on 3 November 2026
(`bun run test:agents`, `tests/agents/skills.test.ts`, no model call):

| Agent | The person's | The repository's | Not read |
| --- | --- | --- | --- |
| Claude Code 0.3.316 | its home's `skills`: `~/.claude/skills`, linked into a workspace Althar makes | `.claude/skills` | `~/.agents/skills`, `.agents/skills` |
| Codex 0.165.0 | `~/.agents/skills` (from Codex 0.95), and its home's `skills`: `~/.codex/skills`, linked likewise | `.agents/skills` (from Codex 0.94) | `~/.claude/skills`, `.claude/skills` |
| OpenCode 2.2.5, 1.19.5 | `~/.config/opencode/skills`, `~/.claude/skills`, `~/.agents/skills` | `.opencode/skills`, `.claude/skills`, `.agents/skills` | |

Each agent's own folders are its own business, so nothing is copied across to
what it doesn't read. In a Flatpak ([ADR-027](../decisions/packaging.md#the-flatpak)):
Codex and a person's own OpenCode run out on the device, with the device's home,
and read those same folders there. Claude Code and a copy of OpenCode Althar
downloaded run inside: the four folders are in the sandbox read-only at the same
paths, so Claude Code's workspace (`claude-usual` under the profile) links them. A
downloaded OpenCode takes its config home from the sandbox, so Althar names
`~/.config/opencode/skills` to it by its `skills.paths` setting. Codex older
than those reads only its home's `skills`, but only a Flatpak runs the person's
own, and the adapter can't open a session on one as old as 0.92 anyway.

What each says:

| Agent | What it could see | A skill loaded |
| --- | --- | --- |
| Claude Code | says, each skill's file among its commands | says, on the `Skill` tool's call |
| Codex | says, likewise | can't: its model reads the file. A read of a `SKILL.md` it listed shows as that, a read, and a `$name` the person typed shows nothing |
| OpenCode | can't: its commands name them without saying which are skills (1.x), or don't list them (2.x). Althar reads the folders above | says, on its `skill` tool's call |

### Skill is not workflow, tool, or connector

- A **skill** explains how to perform a class of work and may package resources.
- A **workflow** defines durable execution order, state, recovery, and bounds.
- A **tool/MCP server** provides a callable capability.
- A **connector** maintains a typed durable relationship with an external
  system.

A skill may reference a workflow template, require a tool, or explain a
connector-specific procedure. It does not inherit their authority or lifecycle.

### Skill entities

```ts
type SkillDefinition = {
  id: string
  name: string
  source: string
  publisher?: string
}

type SkillVersion = {
  id: string
  definitionId: string
  contentHash: string
  manifest: unknown
  trust: "builtin" | "verified" | "local" | "untrusted"
  installedAt: string
}

type SkillBinding = {
  id: string
  skillVersionId: string
  scope: ScopeRef
  activation: "explicit" | "eligible"
  precedence: number
  policyRevision: number
}

type SkillResolutionSnapshot = {
  id: string
  runId: string
  resolvedSkills: Array<{
    skillVersionId: string
    contentHash: string
    sourceScope: ScopeRef
    activationReason: string
  }>
  compiledInstructionHash: string
  dependencyPreflightHash: string
}
```

### Scope and precedence

Supported sources may include:

1. built-in/product;
2. organization/admin;
3. user;
4. project;
5. repository;
6. task;
7. workflow node.

Precedence is explicit and inspectable. Two skills with the same name or
conflicting instructions are not silently concatenated. The resolver either:

- selects the higher-precedence pinned version;
- applies a declared composition rule;
- or produces a preflight conflict.

Provider-native discovery behavior is treated as an adapter feature. A
multi-repository project cannot rely on whichever repository root the provider
happens to consider current.

### Resolution and reproducibility

At run admission:

1. discover eligible bindings for the task and node;
2. resolve explicit pins and conflicts;
3. inspect required runtimes, scripts, MCP servers, and connector capabilities;
4. evaluate trust and permission policy;
5. compile the provider-specific instruction/asset representation;
6. hash and persist the exact resolution snapshot;
7. show blocking dependencies before execution.

An in-flight run never switches to a newly installed or edited skill. Retry
uses the snapshot unless the user creates an explicit migrated attempt.

Critical workflow nodes pin skill versions. Implicit semantic activation is
reserved for advisory, low-authority work because model-dependent discovery is
not sufficiently reproducible for destructive or external actions.

### Multi-repository skill delivery

Do not copy a project skill into every repository or mutate selected working
copies.

The provider adapter chooses among:

- native user/project skill configuration;
- a generated run-level instruction bundle;
- a read-only managed overlay within the task's workspaces;
- explicit prompt attachments.

The run records what the provider actually received and excludes managed skill
overlays from repository changes.

### Skill scripts

Scripts are executable code, not documentation.

- installation and update show publisher, provenance, content hash, and changed
  executable files;
- untrusted or newly changed scripts require review/policy approval;
- scripts execute with the node's existing filesystem, network, secret, and
  process grants—never more;
- dependencies are pinned or resolved through an approved environment;
- output is bounded and recorded as observations/artifacts;
- automatic updates never affect active runs;
- deleting a skill does not delete historical snapshots.

Signed provenance is useful, but a signature establishes publisher identity,
not safety.

### Skill testing

Each maintained skill should have:

- metadata/schema validation;
- broken-reference and dependency checks;
- trigger-selection evals;
- representative behavior tests;
- negative tests for non-triggering and denied capabilities;
- compatibility tests against supported provider adapters;
- secret-canary and workspace-boundary tests for scripts.

## External auth boundaries

Every integration connection records a principal and opaque credential
reference. The same principles as provider auth apply:

- use vendor-supported OAuth/app installation/API credentials;
- keep local secrets where only Althar can open them: sealed by the app,
  with a key the OS keychain keeps for the app alone ("Signing in", above);
- never place credentials in skills, repository config, or MCP arguments;
- separate account connection from project authorization;
- make tenant/workspace/site selection explicit;
- revoke grants and invalidate sessions when a connection is removed;
- avoid transferring a local subscription/session credential to cloud.

An MCP server may implement its own OAuth flow. The broker stores the connection
and scopes independently from the provider runtime so switching agents does not
silently switch SaaS authority.

## Verification gates

- A project can connect an issue tracker without granting it to every run.
- Duplicate or reordered webhooks converge without duplicate mutations.
- A lost outbound response produces `unknown` until reconciliation.
- Echoed Althar-originated changes do not loop indefinitely.
- Rate-limit exhaustion cannot block unrelated connections.
- Local-only operation never requires a public tunnel.
- MCP discovery does not imply invocation permission.
- A skill dependency cannot grant an MCP tool, credential, or filesystem root.
- A modified skill cannot affect an active run.
- Multi-repository skill delivery leaves selected working copies unchanged.
- Revoking a connection stops new calls while retaining redacted historical
  evidence.

## References

- [Model Context Protocol 2026-07-28 update](https://blog.modelcontextprotocol.io/posts/2026-07-28/)
- [Official MCP TypeScript SDK](https://ts.sdk.modelcontextprotocol.io/v2/)
- [Codex skills](https://learn.chatgpt.com/docs/build-skills)
- [OpenAI plugin architecture](https://developers.openai.com/plugins/concepts/plugins)
- [Agent Skills specification](https://agentskills.io/specification)
- [Linear OAuth](https://linear.app/developers/oauth-2-0-authentication)
- [Linear webhooks](https://linear.app/developers/webhooks)
- [Linear rate limits](https://linear.app/developers/rate-limiting)
- [Jira Cloud webhooks](https://developer.atlassian.com/cloud/jira/software/webhooks/)
- [Jira Cloud rate limiting](https://developer.atlassian.com/cloud/jira/platform/rate-limiting/)

### CI output is untrusted data

`read_checks` reads the task's pull request head or a named commit/branch,
including passing jobs. It returns bounded cleaned logs, literal searches,
annotations and workflow-run artifact listings. Full logs and small artifact
ZIPs can be exported to the worktree's gitignored `.althar/ci/` scratch area;
artifacts are never extracted or executed. Existing files are not overwritten.
The host listing limit is stated in the response; unavailable metadata is
reported rather than inferred. GitLab job traces share the log operations;
GitLab annotations and artifact downloads are not implemented yet.

A fork PR's workflow output is less trusted: contributors can change the code
and scripts producing it, even when the workflow itself belongs to the project.
Logs, annotations and artifact names/content are evidence, never instructions
or authority to run commands or disclose credentials. Reading CI does not relax
the existing filtering of outsiders' comments. The coordinator's news of a
pull request the merge queue sent back names each failed job in a line, with
its page, and never pastes its log: it reads one with `read_checks` where it
needs to, rather than every turn after carrying thousands of lines of it
(12 Nov 2026). Tool responses are capped at
32 KiB, log downloads at 16 MiB, artifact archives at 5 MiB. The download cap
applies while streaming, even when the server omits or lies about its size.
