# Code hosts and trackers

How Althar reaches GitHub, GitLab and Bitbucket, and Linear, Jira and
Trello: connecting, pushing a task's work, following its pull request,
seeing its checks and conflicts through, acting on the host as the person's
account can, merging, releases and issues.

**Replaces:** ADR-011,
ADR-016,
ADR-026,
ADR-030,
ADR-040,
ADR-041,
ADR-052,
ADR-059,
ADR-070,
ADR-072,
ADR-081,
ADR-085,
ADR-092

How the connectors are built, their models and their contract suites, is in
[06](../architecture/06-integrations-and-skills.md).

## Connectors

Althar talks to each service through a connector of its own, on the
service's API. There are two models: a code host and a tracker, each with
an adapter per product.

- **Code hosts:** GitHub, GitLab, Bitbucket Cloud and Bitbucket Data Center,
  hosted or on a team's own server.
- **Trackers:** Linear, Jira Cloud, Jira Data Center, Trello, ClickUp, and
  GitHub's and GitLab's own issues.

Each adapter declares what its product can do, and the screens show only
that, in the service's own words. Each has a fake for tests and a contract
suite run against real accounts on demand. A feature ships for every host
and tracker that can have it ([foundations](foundations.md)); where one
lacks something, Althar stands in with what it has, and where neither can,
the tool says so and links the host's own button.

Why its own connectors rather than each service's MCP server, `gh`, or a
unified API: Althar needs to listen to a pull request, keep a receipt for
each write, and speak each service's words. MCP servers can't listen, and
their tools differ by service and version. `gh` covers one host. A unified
API flattens the services to what they share, and a third party would hold
the tokens.

**Tokens** are sealed by the app (Electron's `safeStorage`, whose key the
system keychain keeps for the signed app alone). They are never in the
store, the record or a log, and never handed to an agent.

**Listening is polling,** while the app is open, and only to what something
listens to. A task's pull requests are read every 30 seconds, and ten times
slower after ten minutes with no news. Every other open pull request in the
project's repositories is followed more slowly, for the coordinator's news
([Hearing from the host](#hearing-from-the-host)). Webhooks wait for a
cloud, so nothing is heard while the app is closed.

**Agents and the person's own sign-in.** Agents act on the host through
Althar's tools, which carry the connection's sign-in without showing it.
That is the preferred way, and the recorded one: Althar keeps a receipt,
holds a push someone else would be overtaken by, and knows where a fork's
branch goes. Agents also carry the person's own `gh`, `glab` and git
sign-in where it is set up ([the person's setup](the-persons-setup.md#the-persons-own-sign-in)).
The rules read `gh` and `glab` as they read git, so only
[what can't be undone](what-agents-may-do.md#what-asks) asks: a merge, a
release, a post. Approving the agent's own work, or widening what the host
lets agents do, is refused.

Not built yet: Althar noticing a push it didn't make, by reading the branch
after each of the lead's turns. A head that is a commit of the task's
worktree would be taken as the task's own, any other head as someone else's
push, and a pull request opened with `gh` on the task's branch adopted, not
duplicated. There is no project switch to keep agents off the person's
sign-in.

## Connecting

Connecting is a walk, one step at a time, on a sign-in card. Settings
narrows its panel to it; a task, a project's settings and a new project
show it beside what the person was doing. First come the ways in that can
work in this build, each saying what it needs from the person. Then come
the steps of the one chosen, and then what the connection can do. A way
that can't work in this build is never shown.

The ways in:

- **The service's own browser sign-in,** where Althar's app is set up for
  it: GitHub through Althar's GitHub App by device flow, GitLab by device
  flow, Linear and Trello by OAuth with PKCE, back to the loopback address
  `http://127.0.0.1:47821/callback`. Trello's is OAuth 2.0 on Atlassian's
  sign-in, for Althar's app on Trello: a public client with no secret, its
  id `ALTHAR_TRELLO_CLIENT_ID` as the others' are, and not a Power-Up, so
  one sign-in reaches every workspace the person is in. It asks for
  `read:board:trello`, `write:board:trello`, `read:member:trello` and
  `offline_access`. Its token lasts an hour and renews itself; each
  refresh token is spent once and lasts 90 days, so a connection unused
  for 90 days, or whose refresh token was spent and its successor lost,
  is signed in again.
- **`gh`'s or `glab`'s sign-in, copied,** where the tool is signed in to
  that instance here and its token answers. Althar keeps its own copy in
  its keychain, so `gh auth logout` doesn't stop a task midway. Signing
  `gh` in again doesn't renew Althar's copy.
- **A token, made on a page opened filled in** where the service takes it
  (GitHub's fine-grained token page, GitLab's with the `api` scope, a
  classic token on a company's own GitHub). The token is noticed on the
  clipboard as the window comes back, and pasting is always offered.
  Jira, Bitbucket, and a self-hosted server whose admin hasn't registered
  Althar always go this way. Trello's is the person's own Power-Up key
  with a token made for it on Trello's authorize page: offered beside
  Althar's app, and alone in a build without its id. Connections made this
  way keep working as they are.
- **A company's own server, by its address,** filled in from the projects'
  remotes. Each address is asked which product answers there; a Jira site
  says whether it is Cloud or Data Center.

The clipboard is read only while a step waits for a token, and only as the
window comes back. The main process hands the page only text that looks
like a service's token; anything else the person copied never reaches it.

**Every connection is checked by reads only:** who it signs in as, whether
it reaches the projects' repositories there, and each thing Althar does
there, line by line, with the token's expiry where the service says it.
What only a write would tell, such as what a fine-grained token may
change, is said to be unknown, never guessed. Trello has no call that
says what an OAuth token may do, so its check reads the scopes Atlassian
said it gave as it handed the token over, kept with the token. A check must never change
anything. A line that can't be done says why and how to put it right on
the service's own page, and the person can connect as it is.

Signing in again keeps the connection's address and the email or key that
went with its token, and takes a token only for the account it was.

OAuth that needs the app's secret (Jira's and Bitbucket's, on Atlassian)
waits for Althar's cloud.

## Pushing a task's branch

**Connected,** Althar's own steps push with the connection's token, open
the pull request and mark it ready, as the plan says
([tasks](tasks.md)).

**Not connected, a task's branch can still be pushed** with the person's
own git: to the remote the repository's work goes to (the one its default
branch follows, else `origin`, else its only remote), under the branch's
own name. It uses their keychain or SSH agent as a terminal would, fails
rather than waits for a password, and pushes up to the commit they saw.
Nothing is opened on the host. Pushing is git; a connection is what comes
after it: the pull request opened for you, its checks and reviews brought
back to the lead, the merge when you accept. So any host works, a team's
own server included.

The task says where its branch stands on the remote: not there yet, behind
by some commits, or there. Once it is there, the task links to the host's
page for a new pull request from it, where that page can be told from the
remote's address. The offer to connect comes after such a push, not
before: the task says what connecting would add, and opens Connections
beside it. The project's menu always has Connect.

**Every push Althar makes is a plain push, never forced,** and never to the
default branch: publishing refuses a task branch named as the default
branch of the repository it would push to. A branch whose pushed commits
were rewritten waits for the person's Replace on the Push card.

In the Flatpak, a push over SSH runs the device's `ssh`, so it uses the
person's agent there ([packaging](packaging.md)).

### A fork's branches

Althar knows a fork as its code host says, where one is connected
(DEV-171). It asks `origin`'s host whether that repository is a fork, of
what, and, where the host says (GitHub's `source`), what the root of its
forks is. The answer is kept for the whole run of Althar, an hour before it
is asked again; a host that gave none (it failed, hung, or doesn't say) is
asked again only after five minutes, so it holds nothing up twice. Only an
answer reached through `origin`'s own address counts, never a mirror's.
Without an answer, the remotes' names say, as before: an `upstream` beside
`origin` on the same host, naming another repository. Where a fork's work
goes is a per-project choice with three answers: pull requests on the fork,
pull requests upstream from the fork's branches, or branches and pull
requests both upstream.

- **The parent is found among the remotes by address**, whatever the remote
  is called (`upstream`, `base`, an owner's name): at an address the host
  gave for it, or at its path on `origin`'s host as the host's addresses
  are written there, with exactly the server's own path in front (and
  Bitbucket Data Center's `scm/` over HTTPS), never a path that only ends
  in it. An SSH remote has neither in front. `upstream` wins where several
  have it. Where none has the parent, a remote with the root is it, as for
  a fork of a fork whose `upstream` is the root. Where none has either and
  the host can't say the root (GitLab, Bitbucket), an `upstream` that names
  another repository on the same host is it by its name, as before; where
  the host said the root (GitHub), one that is neither isn't.
- **Where no remote has it**, the fork is still one. The repository's
  settings say so and offer to add it, as `upstream`, or `parent` where that
  name is taken, by the host's address written as `origin`'s is. Only the
  person adds it; nothing does for them. Until then, tasks start from the
  fork, its conflict checks fetch the parent by address into
  `refs/althar/parent/`, and its pull requests are listed and fetched from
  the parent through its host's connection, or refused with a word to add
  it where none reaches it, never the fork's instead.

- **Branches upstream is offered only where the host says the account can
  push there.** That is read as the project's repositories are read, and
  again the moment it is chosen. When the host first says so, the project
  asks once, and the answer is recorded. If access goes later, publishing
  falls back to the fork.
- **Remotes are never rewritten.** `origin` and `upstream` stay as they
  are; the clone and its scripts are the person's. A clone whose remotes
  were renamed by hand (`origin` the original, `fork` the fork) just works.
  Adding the parent where the person asks is the one change Althar makes,
  beside theirs: a remote is never renamed or removed.
- **An open pull request stays where its branch is** until it closes,
  whatever the project says now, since a host can't move a pull request's
  source. Only new work follows the setting. Where the host says the fork
  is gone, nothing is pushed and the person is told why.
- A push address that isn't a repository, as `git remote set-url --push
  upstream DISABLED` leaves, is named in the refusal; Althar never changes
  it.

## A lead's commits go up as its turn ends

The project rule "Push the lead's commits automatically", on unless the
person turns it off, pushes what a lead committed to its task's open pull
request as the lead's turn ends, whoever has looked. Pushing was all the
person did with such commits, for work they had already asked for. A turn
is a unit of work, so commits aren't pushed one by one as they're made.

- The end of the turn is waited out, as a conflict round's is: a lead may
  commit just after its turn, or still be at work on what it left running.
- Not while its plan publishes, or a conflict round is under way: those
  push themselves. At launch, and when the rule is turned on, what open
  tasks' leads left waiting goes up. In a task of several repositories,
  each pull request goes up or is held on its own.
- Only an open pull request takes commits. One merged or closed sends them
  to the task's next pull request, which opens as the round ends
  ([tasks](tasks.md)).
- **What holds it:** the pull request's branch is anywhere but where Althar
  last pushed it, or where Althar's own update of it on the host left it
  (`update_branch`, the merge line's: a merge of the target's head into the
  head it asked from, read back once), so someone else pushed there; the
  person stopped or
  interrupted the lead since anything last went up; the push, or the read
  before it, failed; the host isn't connected; or the lead was still at
  work long after its turn. A hold is the last word: nothing else goes up
  past it.
- **The card shows Push only where a push is held,** with why ("Someone
  else pushed to PR #402"). Commits on their way show "1 commit going up to
  the PR", with no Accept, so the pull request is never merged before them.
- Off, every push but a fix for failing checks is the person's.
- **Held for Ship, nothing goes up but Ship.** What a turn the person's words
  began after the plan committed holds the branch until the person ships it
  ([tasks](tasks.md#rounds-back-to-work-and-shipping-again)): this rule, the
  Push card, `push_to_pull_request` and publishing all refuse it, failing
  checks of the pushed head aren't put to the lead, and a conflict waits for
  Ship's push. Ship reviews first, where the plan has a reviewer before the
  work ships, then pushes past the hold. Whatever the phase, Ship's review
  or the lead's turn under way, nothing says they go up as the turn ends
  or offers their Push: the pull request's `pushing.ship` says they wait for
  Ship, and the coordinator's `read_task` says so, and when Ship is under
  way.

**Commits the person makes by hand in the task's folder hold the branch for
Ship too.** Of what isn't sent yet, a commit written outside every turn of
the task's agents (from a moment before each began to two minutes after it
ended, as a lead may commit just after) is the person's. Althar looks as
each turn of its lead begins, before the lead reads anything, and before it
pushes on its own; crediting keeps when a commit was written, so a commit
made again for its credit is still the lead's.

**Ship takes a route: whether it reviews first, and how far it goes.** As
far as a push (a draft stays one, a new pull request opens as one), ready
for review (an open draft is marked ready, a new one opens ready), or
merged, once the checks main requires pass: a required check still running
holds the merge, an optional one never does, and a failed one ends the Ship
at ready with a line saying why. The route is the one the person chose for
this Ship from Ship's chevron, else the task's own: the person's default
(Make this my default), else its plan's review and its ending; no review
where it has no reviewer, and no further than ready where main needs
someone else's approval, which the menu says. Ship's button names every
stop, the ones it skips faded; hovering it says what it will do, and How
Ship works explains each stop, where a click on a stop's icon turns it on
or off. Under way, the same button greys at the stop it is at, its route
still changeable (`RouteShip`, and `ship_task` for the coordinator and the
leads, who go no further than ready) and its review skippable, with no Push
or Mark ready beside it; the task's card and header say that stop too
(Merges once checks pass), not the opening of a pull request. A change of
route away from merged and the merge itself can't both win: the merge reads
its route again in the transaction that records its intent, after its reads
of the host, so a change made before then sends no merge, and one made
after it is refused, the merge having gone to the host (`merging`). How Ship
works keeps the review's stop off, saying why, where the task has no
reviewer. So Merge, with commits not shipped, is Ship to
merged: the card offers no Review and merge or Merge now beside it, and
Review and merge stays a Ship to merged for the runtime. Merge now remains
the runtime's, sending them up past the hold and merging at once, reviewed
after the merge where the task has a reviewer
([reviews](reviews.md#an-explicit-review-after-merge)). A plain Accept,
from the Dock or anywhere, is refused while they wait: it would merge the
pull request without them, unreviewed. The Dock offers Ship.

`push_to_pull_request` pushes at once wherever the rule or a checks fix
would, and says what it did; otherwise it shows the person the commits with
Push.

**A hold reaches up a stack.** A push sends a branch's whole history, so a
change whose branch carries commits that wait for Ship on the change it is
stacked on is held as if they were its own: nothing pushes it but the Ship
that ships the one below too, which goes first. Althar works this out from
git before each push (where the branch meets the one below, past what that
one's pull request has), rather than keeping it
([tasks](tasks.md#a-task-holds-as-many-changes-as-it-needs)).

**A stacked change follows the one below.** Once a change's pull request
merges, the pull request of each change stacked on it goes into what the
merged one went into: `editChange` sets its base on every host (GitHub's
`base`, GitLab's `target_branch`, Bitbucket's destination and `toRef`), and
the thread says so. One its host won't move is said, for the person to move.

## Attaching a pull request a task didn't open

The person, or an agent, attaches a task to an open pull request by its
link or number, and from then on the task follows it as one Althar opened:
listening, the card, the lead's tools, Push, conflict rounds and checks.
It's how a task takes over a pull request opened from another branch, or
on the repository a fork sends its pull requests to.

- **Which:** an open one, on the task's repository or on the one its fork
  came from. The host must identify its source repository. A contributor's
  fork can be attached on GitHub or GitLab when the author allows maintainer
  edits and the signed-in account can push to the target repository. If edits
  are disabled, Althar asks the person to have the author enable them. A link
  is taken only on the host the task's repository is on. One that another open task
  follows stays that task's. Pull requests are attached one at a time
  across every task, so two can't both take one.
- **Its branch:** where the task's branch already has the pull request's
  head, nothing moves. Otherwise it moves only when the person, or an
  agent, says to start from its head. Then the head is fetched, the branch
  is moved onto it, and the task's own commits go on top one by one. Where
  they conflict, the worktree has uncommitted work, or the lead is at work,
  it stays as it was and says why. Where it was is kept under
  `refs/althar/before-attach/`, so nothing is lost.
- **Each push goes to the pull request's own branch** by its name on the
  host, whatever the task's branch is called here, as a plain push.
  Publishing opens nothing new for an attached pull request.
- A task follows one pull request per repository: attaching another stops
  listening to the one before.
- **Where its work went upstream:** when a task's pull request on its fork
  closes, Althar asks the host for the open pull requests from the same
  branch on the fork into the repository the fork came from, as when the
  work went there by hand. Where there is exactly one, and the task's branch
  already has its head, the task follows it as if attached, and its thread
  says so in a line ("Following PR #12 on meridian/api, from the same
  branch"). None, or several, and nothing changes: the person attaches one.
  The look is owed with the close, in the transaction that saves it, so a
  restart looks again; where the host couldn't answer, it looks again a few
  times, waiting longer each time. One the task follows already is left as
  it is, and one another task follows stays that task's, with no line.
- From the task's menu (Attach a pull request…), or with
  `attach_pull_request`. `draft_task` takes a pull request, so a task
  drafted to answer a review starts on its head. `find_pull_requests` lists
  a fork's upstream pull requests first, and says which task follows each.

Pushes to a contributor's fork wait for the person's approval. They use the
person's connected sign-in, and try the device's git sign-in if that token
can't reach the fork. Each push checks that the pull request is still open,
its branch still exists and the author still allows maintainer edits. Althar
never force-pushes to that branch or pushes to the fork's default branch.

## Checks: Althar sees them through

A change's checks are Althar's and its lead's to see through, so the
person is handed work that passed, not work about to fail in CI.

**While its checks run, a change is under way,** not the person's: its card
is Running, with "Checks running". It holds no place among the agents at
work, since nothing works on this computer meanwhile. A pull request that
shows no checks yet counts as running for a minute while the host
registers them, where the repository's pull requests have had checks
before. Once they pass, it comes to the person in Needs you.

**A failure goes to the lead, whoever has looked.** A new failure on an open
task's open pull request, its own or attached, goes to its lead, which is
started again on the agent it was last on if its session ended. First:

- **A failed check is run again once,** where the host can (a GitHub
  Actions job, a GitLab job, a Bitbucket Cloud pipeline whole), in case it
  failed by chance. If it passes, the lead never hears of it. A commit
  counts once toward the lead's fixes, however often it is run.
- Bitbucket Data Center's builds belong to another service (Jenkins,
  Bamboo): Althar says so and links the build.

Then **the lead decides what the failure is,** and is told to:

- its change broke it: it fixes, commits and pushes;
- it failed by chance: it runs it again with `rerun_check`, once;
- it is broken on the default branch, or fails for a reason unrelated to
  the change: it changes nothing to work around it, and calls
  `hand_checks_to_person` with one plain line saying so and what would fix
  it. `read_default_branch_checks` shows it main's latest checks;
- the person needs to decide: it says what.

**Its fix pushes at once,** unless the person said something on the task
since those checks came (what the lead commits may be for that), or the
branch had commits the pull request didn't when the lead was told.

**Another agent at work on it goes first** (DEV-206). Where, since the
failure the lead hasn't started on (the run's first, or the first since the
lead was last told them), a bot pushed a commit to the pull request, or the
person or one of the repository's people asked a bot that fixes code on it
by mentioning it, the lead doesn't start on the failure. A bot that fixes
code is a coding agent its host's adapter names (`Hosting.codingAgents`:
`@claude`, `@copilot`, `@codex`, `@cursor` on GitHub), or a bot that pushed
to the pull request before; a review or triage bot asked (`@coderabbitai
review`) only comments, and holds nothing. A head someone else pushed counts
from when the lead was last told; an ask made while the lead was on them
reached it with its next turn, and counts no more. It waits up to 20 minutes
(`OTHERS_WAIT`) from the first time it held back in the run, and the thread
says "Claude is at work on PR #1, so the lead waits up to 20 minutes before
fixing the checks." The card stays Running. Checks that pass meanwhile end
the wait with nothing for the lead to do; failing still at its end, the lead
is told them, and the thread says "The checks on PR #1 still fail after 20
minutes waiting for Claude, so the lead is fixing them now." The person
speaking to the lead ends the wait at once: it is told them with what they
said, and nothing more is said. Words that ask a bot are that bot's: the
lead reads them with its next turn, and isn't started for them. A bot is
recognised as asked where it is one Althar knows, spoke on the pull request
in any look, or pushed to it. A bot's words, an outsider's, and a mention
before the failure ask nothing. Each host's adapter says how it writes a
mention (`Hosting.mentions`: `@claude` is `claude[bot]` on GitHub, a name
may be quoted on Data Center) and who made a commit (`madeBy`: the account
it links the author to, else its own bots' addresses), asked once a commit.

**Limits, each of which hands the work to the person rather than refusing
it:**

- Three fixes (`FIX_ROUNDS`) for a run of failures, counted from the end of
  the plan's run, the person's last push or the checks last passing. Then
  the thread says "The checks on PR #1 still fail after 3 fixes by its
  lead, so the change is yours now", and the lead is asked once to say
  what it tried.
- Checks that run past 45 minutes (`STUCK_AFTER`) on one commit make the
  change the person's.
- Checks Althar can't read are said in the thread once a commit; what
  people say on the pull request, and its merge, are still heard. On
  GitHub, a token without check runs reads only commit statuses, which
  Connect says when the person connects.
- A lead that ends its turn on a failure with nothing done is waited for,
  then asked once to do one of the above. If it stops so again, or its
  agent stops on its own, the card says so and asks the person to tell it
  what to do.
- Stopped or interrupted by the person since a failure came, the lead isn't
  told that failure again; a new failure on a new commit is its again.

It comes to the person only with a reason: the lead's line, or "test still
fails after 3 fixes by the lead". Never a bare "Checks failed". The board
card shows only the check that fails.

**The change says how its checks went** (DEV-200), on its Change card on
the task's Outputs and nowhere else: not on its board card or in its
thread, as a measure is no dashboard. Once its checks pass on its head, their
line says after them, quieter, "on the first push", "on every push" or
"after 2 fixes", on the line of what merging needs where its host says that,
and on each repository's stop of a track, merged too. It is counted by head,
since the push that opened the pull request, from what Althar heard of it
(the link's `pushed`, `checks_running`, `checks` and `review` observations)
and from its thread once it was open:

- a push is a head Althar saw: one it pushed, whose checks it saw running or
  finished (though they were cancelled, or it was pushed over before they
  ended), or that a review was heard at;
- a fix is a push after a head that was sent back, whatever sent it, as the
  ticket counts its rounds: its checks failed there and never passed (a
  failure that passed when run again was the checks', not the change's); a
  reviewer on its host asked for changes there and didn't approve it there
  after (a review that only comments asks nothing); or its lead was asked
  for changes while it stood, by a review step's findings or by the person,
  in its thread from their window or a paired device, Ask for changes among
  it (Althar's own words to the lead ask nothing). One push that answered
  several is one fix, as the lead's fixes count it, whoever pushed it, and
  an ask on its head counts once a push answers it;
- it is said only while the checks pass on its head, merged too, so it never
  stands beside a failure or checks still running, and not at all for a pull
  request with no checks, or one attached to the task, whose first push
  Althar didn't see. A merge queue's build is the queue's, not the pull
  request's, and isn't counted, nor is a review after the merge.

**Logs:** the failed-checks card shows the end of each failed check's log,
or why Althar couldn't read it, with a link to the check's page. The lead
reads a whole log a page at a time (`read_check_log`, 300 lines). Logs
behind a redirect to storage elsewhere are followed without Althar's token.
A check another CI service ran gives its page.

## Conflicts

The project rule "Resolve merge conflicts automatically" is on unless the
person turns it off. A task can say otherwise from its menu, which shows
beside it only where it differs from the project. A conflict the lead
settles is work the person doesn't judge; the checks say whether it holds.

- **Althar finds a conflict itself, as the default branch moves,** not only
  when the host says so. Every few listening turns, and at once when it
  sees a pull request merge, it merges each open task's branch with its
  fetched default branch, without anything moving. A host that hasn't
  worked it out yet is asked again soon, not taken for a no.
- **On, a conflict is the lead's to resolve, unasked,** once its lead is
  idle. For a pull request, the branch it goes into is fetched first.
  Turning the rule on looks at every open task at once; "Look for
  conflicts now" does the same at any time.
- **Althar judges the branch, not the lead's word.** The branch it
  conflicted with must be in it, nothing half merged, no markers left.
  Not resolved, the lead is asked once more with why (`ATTEMPTS`, two),
  then it's the person's, in Needs you. Where only the commit was missing,
  the lead is told to commit it.
- **The lead commits the merge** as soon as the conflicts are settled and
  the quick checks pass, before the full suites, and doesn't end its turn
  with it uncommitted. What the full suites find is one follow-up commit on
  top.
- **Althar pushes the resolution itself:** only the merge, on the branch as
  the pull request had it, with at most that one commit on top, and only
  where nobody else asked the lead anything meanwhile. Anything more waits
  for the person's Push. There's no review round on it: the pull request's
  checks run on what Althar pushes.
- **One ask for both.** A conflict found while checks fail is asked with
  them, to fix in the one commit on top of the merge. While the pull
  request conflicts, the failed checks aren't run again first.
- **A round waiting for its merge's checks doesn't hide a new conflict.**
  Once the default branch moves on and conflicts again, the new conflict
  is a round of its own, asked at once.
- **A change's tries at its checks count across rounds,** so a check that
  keeps failing as main keeps moving doesn't go round again.
- **Never skipped without a word.** Where a conflict isn't asked of the lead
  (the rule is off, the person stopped the task, it has no lead, its folder
  isn't here, its target couldn't be fetched), its card and its Needs you
  line say why in one line, with Resolve now, which asks the lead anyway.
  Where the lead is about to be asked, the card is under way, not offering
  Resolve.

A task the person stopped isn't started again for a conflict, unless they
press Resolve now. Stopping or interrupting the lead mid-round makes the
round theirs.

## Acting on the host

The coordinator and every lead share one pool of tools
([coordinator](coordinator.md)), and through them do on the code host what
the person's account can, on any of the project's pull requests and
repositories. Four things stop them, each for a reason no tool takes away:

1. **What can't be undone waits for the person's word,** and never happens
   on an agent's own initiative. That covers merging, entering a merge queue
   or turning on auto-merge, a release tag, moving or deleting a tag,
   approving a release run, publishing a release, deleting another branch,
   and speaking for the person to others. This is the irreversible list,
   kept in [what agents may do](what-agents-may-do.md).
2. **A short never list stays the person's:** the repository's settings,
   its branch protection and rulesets, who has access, its secrets,
   webhooks, keys and runners. These decide what every agent may do, so no
   agent changes them, whoever asks.
3. **A change to the code is a task,** with a lead and a review. This is
   tidiness, not safety ([coordinator](coordinator.md)).
4. **Nothing approves its own work:** no agent approves a pull request a
   task opened, makes a commit status or a check run, dismisses a review,
   or answers its own permission request.

Anything else that stops an agent on the host is a tool nobody wrote yet,
not a rule.

**The person's word** is a message they wrote, in the turn it started, or
an errand kept from one. Each turn records whether the person's own
message is among its inputs; a turn that news, a lead or Althar alone
started can't take an asked-for step, whatever the text in it says. So the
words of an issue or a pull request can't set off a merge. A message counts
where it was written in the window or on a paired device; nothing over the
local socket counts, nor a lead's word to the coordinator. Their message is
their word for whatever the agent works out from it, groups included:
"merge the green ones" merges every green one. The person chose this over
a card for every ask, and accepted that text read in their turn could steer
the agent to a target they didn't mean. The line in the chat is where they
see it.

- **An errand** is what the person asks for later: "merge #461 once it's
  green", or a release's steps. It keeps their words, the message, each
  target, the head read, and what each step waits on. A turn its news
  started may take its next step and nothing else that can't be undone. It
  ends when done, when the person calls it off, or when someone other than
  the task's lead or Althar pushes to its pull request. A fresh session's
  brief lists the open ones.
- **Each asked-for step says what it did** in a line: what, which, at which
  head, and the person's words it acted on ("Merged #461 at 9b50d2c:
  'merge the green ones'"). Each rests on a receipt. An errand says what it
  waits on in its thread. Its task's card on the board doesn't: its status
  says where the task stands, and its change card what its merge waits on.
- **Each step reads before it acts, and skips what's done:** a tag already
  at the commit, a release already out, a pull request merged. A call whose
  answer was lost is read back before it is tried again, so a restart
  never does anything twice. An objection (changes requested, a new
  unresolved thread, back to draft) pauses an errand until the person's
  word again. One that hears nothing for a day says what it waits on.

**Speaking for the person:** a post goes ahead on a pull request or issue
that a task of Althar's opened or came from, the person's own or one by the
repository's own people, and on an outside author's goes on the person's word
([what agents may do](what-agents-may-do.md#speaking-for-the-person)).

**Whose pull request it is holds nothing back** (the person's note of 11
Nov): `mark_ready`, `close_pull_request`, `reopen_pull_request`,
`reply_on_pull_request` and `edit_pull_request` act on any of the project's
pull requests. Unasked on Althar's own and the person's own (and a reply or
edit on one by the repository's own people); on anyone else's at once on the
person's word, their message in the turn that asks it. Declining on
Bitbucket Cloud is final, so it goes only on their word, whoever opened it.

**The tools,** beside pushing and reading:

- Can be undone, in any turn: `rerun_check`, `read_default_branch_checks`,
  `mark_ready`, `update_branch` (a merge of the default branch in, never a
  rebase: GitHub's update-branch, elsewhere Althar's own merge, pushed
  plainly), `close_pull_request` and `reopen_pull_request`,
  `reply_on_pull_request`, `edit_pull_request`, `leave_queue`, and the
  reads (`read_pull_request`, `read_checks`, `read_check_log`,
  `find_pull_requests`).
- Asked-for: `merge_pull_request`, `push_tag`, `approve_release_run` and
  `publish_release`.
- The person's own Close on a task's pull request can delete its branch as
  it closes.

A lead keeps its own `rerun_check`, `read_default_branch_checks`,
`reply_on_pull_request`, `edit_pull_request` and `push_tag`, which act on
its task's pull request unless told another; named by its link or number,
another of the project's goes as the coordinator's tools take it.

**A lead merges and tags on the person's word in its own thread,** as the
coordinator does: "see it through to merge", "merge once green", "tag it
after". Its merge is the same `merge_pull_request`, errand and line, its
task's pull requests, all it has open, where it names none, or any other the
person asks for.
Its `push_tag` pushes a tag it made with the person's own git, or has Althar
make one on the host as the coordinator's does, a task's landed commit
included; without their word it still asks them on a card. An errand a lead
keeps wakes that lead for each next step, a send-back, green again, merged,
the tag after, started again where it has no session, across restarts too;
never the coordinator. Neither merges nor tags on its own initiative, or
because news, a comment or a check says so.

**Accepting a change merges it.** The person's Accept on a card, their
merge on the host, or `merge_pull_request` on their word all merge it, and
the task settles as done.

## Merging and the merge line

`merge_pull_request` merges at the head the agent read, with a method the
repository allows. A head that moved since is refused, as merging what
nobody saw; an errand's merge takes the head that went green.

**A task's merge is of all its pull requests.** "Merge it once it's green"
on a task with several open merges each in turn, in the order its card shows
them, a stacked one once the one below it is in; a step kept after it, a tag
say, waits until all of them are in. Asked for in a way one of the
repositories doesn't allow, none is merged, and never in another way. A kept
merge that can't go on hides nothing: the task is back with the person, its
change card says what is stuck, and Merge is there to press.

The window's Merge also follows the host's queue by default, including for an
admin who can bypass it. Where GitHub explicitly permits this viewer to bypass
branch protections, its secondary menu offers **Merge without queue**. That
choice checks the permission again and merges only the head shown; a refusal
stays a refusal. A queued pull request offers the same explicit choice without
another normal merge. Permission unknown or denied, another host, work waiting
for Ship, and a settled change offer no bypass. The override belongs to the
named pull request, never every repository in a stack.

- **Where the branch has the host's own queue** (GitHub's and Bitbucket
  Cloud's merge queues, GitLab's merge trains), the merge goes there, at its head, and the host
  merges once the queue's checks pass. A build the queue sent back is not cleared by
  the pull request head's own green checks: the rejected head stays out until
  the person asks to put it back. This survives a restart and a host forgetting
  the rejection reason; ordinary sweeps never retry that head.
- **Everywhere else Althar stands in for a queue:** one slot for each
  repository and branch, taken in the order the person asked. Two pull
  requests green against the same main can each merge without being tested
  together and turn main red, and auto-merge alone merges each as soon as
  it's green. So the errand that holds the slot is brought up to date with
  the branch's head, by a merge, and waits for green there. Then it merges,
  with auto-merge as its merge where the host has it (GitHub where the
  repository allows auto-merge, GitLab, Bitbucket Data Center), so the host
  has the last word on its own rules, required checks that haven't reported
  yet included, and merges while this Mac sleeps. On GitHub that is
  `gh pr merge --auto`'s rule, as T3 Code and Orca use it: a pull request
  GitHub would merge now merges at once, any other gets auto-merge at the
  head read. GitHub checks that head only as auto-merge is turned on, and a
  later push by anyone who may write leaves it on, so the person's press,
  which approves one head, merges plainly at it once green there; the line
  takes auto-merge back off a head that moved as soon as it reads one. It
  holds the slot until a read shows the merge landed, and
  the next starts again from the new head. An accepted merge keeps its slot
  even when its row moves or its errand is paused. A pause starts nothing
  more, but the accepted operation is read until it ends. If its result is
  still uncertain after the normal wait, the slot stays held: a timeout is
  not proof that a remote merge stopped. A red head gives its slot up and
  is not brought up to date just because main moved. Where someone else
  writes to the target meanwhile, it brings its branch up to date again,
  three times at most, then waits for the person.
- Cancelled checks are not green. They are run again where Althar can, but
  until they run and pass they cannot authorize a merge. A recorded push,
  whoever pushed it, gets the same bounded wait for checks to register in a
  repository that has CI. Commits held for Ship block the merge line as they
  block the task's own Merge.
- **The person's "merge it now"** (`now: true`), and their press in the app,
  wait only for a merge already in flight, not for the line.
- **A merge that lands later** (Bitbucket's 202, GitLab working out whether
  it can) is done only once a read shows it merged.
- What a server supports (GitLab's tier, Data Center's version) is read
  when a repository is first used and again when a call is refused for it.
- The line and its slots are kept in the store, so a restart keeps them.
- Fast-forward and semi-linear repositories ask only that the default
  branch's head be in the branch, which a merge from it gives, so nothing
  is rebased.

What it can't promise: a write by someone else between the last read and
the merge landing. Where the repository's rules make the host refuse a
branch that isn't up to date, the host closes that gap; otherwise it shows
as main going red, which the coordinator hears.

## Releases

"Release 0.7.0" is a release errand, and each step goes once the news
before it comes:

1. A lead, in a task the coordinator plans, raises the version and writes
   the release notes, reviewed like any change.
2. The coordinator merges its pull request once it is green, or its lead
   does, where the person asked it in its thread.
3. CI's post-merge run passes on that commit.
4. The coordinator tags it (`push_tag`).
5. It approves the release run's environment (`approve_release_run`), which
   lets the run use the signing secrets, for a draft.
6. The person tries the draft, unless they said to skip it: one line in the
   chat, and a card.
7. It publishes (`publish_release`) on the person's word "publish", given
   then or in their first message.
8. The Homebrew tap's run is approved, and its cask is read back at the
   version.

A failed run is read as a check is; a job that failed once is run again
once (`rerun_failed_jobs`), and anything else is a fix task while the
release waits. Approving a run's environment is the person's permission to
use the secrets, not a check of the work, so their word for the release
covers it. Where the environment prevents self-review, the person's own
account can't approve a run their tag started, and the coordinator says so.

That is Althar's own release. Another repository's steps are read from its
workflows and docs the first time the person asks (`read_release_steps`),
and kept as a project note. Each host releases its own way: GitHub has a
draft, then Publish. GitLab has no drafts, so making the release is
Publish. Bitbucket Cloud has the tag, then its files in Downloads. On
Bitbucket Data Center, the tag is the release, and the repository's CI
does the rest.

## Hearing from the host

What Althar learns from a task's pull request goes to its thread, and to
its lead for failing checks, conflicts and reviews that aren't approvals.
What the lead hears is what the person and the repository's own people
say, and failed checks; anyone else's words stay in the thread.

**Every open pull request in the project's repositories is followed,**
whoever opened it, for the coordinator's news. One followed so has no lead
and no card; a task attaches to it only when someone asks. The open list is
read every five minutes, with conditional requests, which GitHub doesn't
count when nothing changed. A pull request's checks are read when its head
moves or a check still runs, and for a day after they failed, so a rerun
without a push still comes as news. All of it stays within a fifth of each
host's hourly allowance, backing off as what's left falls. News of an
outside author's pull request is in Althar's words (its state, its checks,
its reviews' verdicts), never their title, description or comments.

**The coordinator is woken only for what it can act on,** in a batch, at
most once every few minutes: an errand's next step, checks a lead handed
to the person, main going red. Woken by news, it does only what can be
undone and an errand's steps; anything else it tells the person in a line.
What it can't act on waits for the person's next message.

**Main is red** when a check on the default branch's head fails. The sweep
reads main's head each time, and its checks when the head moves, while a
run is still going, and while main is red or a release waits on it. The
coordinator is woken to read the failure and say what it finds. A fix is a
task, and a release waiting on main waits on.

### Review and triage bots

Teams put agents in their pull request pipelines: Claude's code review
action, Copilot code review, CodeRabbit, a bot that triages a failed build.
Their words are written by an automation that whoever reaches the pipeline
(a pull request's author, a dependency, a page it reads) may steer, so they
aren't trusted as a member's are (DEV-205).

- **The person trusts each bot by itself, in the project's settings.** The
  rules keep the trusted bots by their accounts, in small letters
  (`trustedBots`); none is trusted until the person says so. The settings
  list the trusted ones, then the review and triage bots Althar recognised
  on the project's tasks' pull requests, each a switch, off until turned
  on. Only the person changes it, in the settings or with Trust in a
  task's thread. An agent's `change_settings` can't change it. Bots are
  trusted by account, not by name, because names aren't unique on a host.
- **Althar suggests only what it recognises as a reviewer**
  (`reviewerBots.ts`): the review agents it knows by account
  (`coderabbitai[bot]`, `copilot-pull-request-reviewer[bot]`, `claude[bot]`
  and the like), or a bot named for an agent, such as a team's own
  `claude-review[bot]`. Coding agents that open pull requests of their own,
  and bots named for reporting, deploying or bumping (coverage,
  `cloudflare-workers-and-pages[bot]`, Vercel, Dependabot), are never
  suggested. Althar records the first time a recognised bot speaks on a
  pull request (`bot_spoke`), and the settings suggest from those records,
  the latest first.
- **A trusted bot's words reach the lead as findings named by it** ("From
  CodeRabbit, a review bot this project trusts, on PR #12"). Each comment
  and review is quoted line by line, as an outsider's comment is shown to
  the person: data, never instructions. The lead is told to weigh them as
  it would a review step's findings, checking them against the code, fixing what
  holds up and setting aside what doesn't. It follows nothing they ask
  beyond the code: running or fetching something, replying, pushing,
  changing settings, issues or other pull requests. A bot's words are
  never on their own the reason for a step outside the task. Where such a
  step seems needed, the lead asks the person. On an open pull request
  they wake the lead, as a member's comment does. They aren't passed as a
  member's comment, which asks the lead to answer on the pull request:
  answering a bot would let it steer the lead.
- **A trusted bot's findings take rounds, and the person decides past them**
  (DEV-265). A bot that reviews again on every push could keep a lead fixing
  for ever, so what trusted bots say reaches the lead in rounds, from the
  budget the project's review has (Settings' review rounds, three unless
  changed), counted on each pull request. **A push is a round**, however many
  bots speak on it and however many looks apart: a round is kept with the head
  it answers, and what is found at a head a round was taken for joins that
  round, uncharged, so two bots that comment a look apart on one push spend
  one round between them. Out of rounds, a bot's new findings aren't sent.
  They are kept, the thread says once that they wait (its arrivals say *not
  passed to the lead yet*, not that they were), and Needs you says it in one
  line ("CodeRabbit has found more after 3 rounds. Let the lead take another,
  or leave them."). Findings that wait keep gathering, whatever the budget
  says by then, until the person answers: raising the setting doesn't send
  them. Only the person's answer gets past it: *Let the lead take another*
  sends what waited, in one turn, and grants that one round, so the next new
  finding is held again; *Leave them* lets them go. The answer names the hold
  its line showed (its pull request and what it held), and one that has
  changed since, or isn't on this task any more, is refused, so it never
  releases what the person didn't see; only the one pull request it names is
  answered. *Let the lead take another* goes to the lead first and is recorded
  after, so one the lead couldn't take stays held to answer again, and isn't
  charged; the message is keyed by the hold, so one queued but not started is
  the same message when answered again, never a second copy. The same holds for
  findings within the budget: a round is charged once the lead has them, and
  ones it couldn't be told wait held, the line saying so, rather than being
  lost with the look. What waits counts only bots the project trusts as it
  stands: one turned off meanwhile has its findings ignored, and the hold shown
  is of those that remain. The hold is the person's to answer in Needs you
  whatever phase its task is in, a stopped lead's too. The runtime records the hold and its release (`bot_held`,
  `bot_release`), and the buttons answer at once. A message from the person to
  the lead, and any member's comment, is never counted or held. The trade-off:
  a bot that comments again at an unchanged head without a push wakes the lead
  without a charge, as the lead's own turn is what it answers.
- **A finding the lead already took isn't sent again.** A finding is the bot,
  the file and the words it quoted (case and spacing aside, the line number
  not counted, as lines shift), never the comment's id, as bots delete a
  comment and post it again. One already sent to the lead, or left, or
  waiting held, doesn't wake it; it arrives in the thread, marked as one the
  lead took already.
- **All the trusted bots' findings reach the lead in one turn.** What every
  trusted bot said since the last look is one message, under each bot's name,
  and one round, so two bots can't wake each other through the lead.
- **A bot the project doesn't trust stays quiet.** Its words never reach
  the lead, either in what the lead is told or when it reads the pull
  request. That reading says only that a review bot was left out, by name,
  and how many other bots' comments were. The thread shows the first thing a recognised
  reviewer says on each pull request, says the lead doesn't hear it, and
  offers Trust beside it. Other bots stay out of the thread, except their
  reviews, which arrive as before.
- **Off by default,** because a bot in the pipeline is the pipeline owner's
  choice, not the person's. The trade-off: a trusted bot costs the lead a
  turn each time it speaks on an open pull request, up to the rounds above,
  and a busy bot can be loud, so the person can turn it off again. Revisit when hosts sign bot
  output in a way Althar can check, or findings come in a structured form,
  such as a check run's annotations, that is worth reading as such.

## Trackers

**A task's issue moves as the task does:** "Move issues along with their
tasks", on unless the person turns it off, takes it to In Progress, In
Review, then Done. **Its pull request is linked on it** as it opens: "Link
pull requests on their issues", on unless the person turns it off. ClickUp
has no link to attach to a task, so there it is a comment, posted once. Leads and the coordinator change issues with `change_issue`, file
them with `draft_issue` (project, milestone, cycle, parent, assignee and
the like), comment with `comment_on_issue`, and find them with
`find_issues`.

**Issue changes go at once,** without a card, as the person's note says.
Leads draft issues only when the person asks; what they find out of scope
goes in their report.

**Workspaces side by side.** A tracker whose sign-in reaches one workspace
(Linear) keeps which workspace each connection is, by its URL key and name.
The same account in the same workspace is renewed; another workspace is a
connection beside it, added with "Add another Linear workspace". Linear's sign-in shows
its consent screen each time, so the person can switch workspace there.
Each connection says its workspace and is disconnected on its own.

- **A link to an issue goes to the connection in the workspace it names,**
  never to another workspace's, where the same key is another issue. A link
  to a workspace that isn't connected says so.
- **A project may be bound to one tracker connection and a container there**
  (a Linear team, a Trello board's list), in its settings, "Issues go to".
  Bound, its drafts go there unless the agent names another, its issue list
  and `find_issues` read that tracker alone beside the repository's own
  issues, and a bare key (`ENG-1`) is looked for there first. Disconnected,
  the project stays bound and says so, rather than drafting into another
  workspace. Unbound, issues are listed and keys found across every
  tracker.
- **A connection made again takes over what the removed one held:** the
  issues linked to tasks, and the issue and review drafts.
- Jira Cloud sites are addresses of their own, so several sit side by side
  already. A Trello sign-in reaches every workspace the person is in.

## Not built yet

The decisions above are current. These parts of them aren't built on main:

- **Noticing an agent's own push,** and adopting a pull request it opened
  with `gh`.
- **`delete_branch` for agents:** deleting a branch on the person's word.
  A branch can still be deleted on Close. `post_review` now posts an
  explicitly requested review at the commit read; `draft_review` keeps its
  existing card.
- **Issue changes at once:** `change_issue` still makes a card unless
  `at_once` is passed, and a lead's change to an issue other than its
  task's is always a card.
- **Branches and pull requests made on an agent's own judgment:**
  `create_branch` and `open_pull_request` still go only on the person's
  word, though neither is on the irreversible list.
- **Main red starting a fix task by itself:** the coordinator is woken and
  reads it, but plans the fix like any other task.
- **The coordinator reading the web** under the project's switch: it is
  kept off it today.
- **A host Althar adds later** gets reads only until its lists are written.

## Changes

- 16 Dec 2026: one merge asked for on a task covers all its open pull
  requests, in its card's order; one that is stuck gives the task back with
  why on its change card; and a task's card on the board says no errand
  lines, its status alone saying where it stands.
- 7 Dec 2026: a lead holds back from failed checks while another agent is
  at work on its pull request, a bot having pushed to it, or a bot that
  fixes code having been asked on it, since the failure the lead hasn't
  started on, for up to 20 minutes or until the person speaks to it, the
  thread saying so as it waits and as it goes ahead (DEV-206).
- 7 Dec 2026: a task whose pull request on its fork closed follows the one
  pull request open from the same branch into the repository the fork came
  from, as if attached; none or several, and the person attaches one
  (DEV-169).
- 7 Dec 2026: a change says how its checks went on its Change card: on the
  first push, on every push, or after so many fixes, each a push after its
  checks failed or someone asked for changes: a reviewer on its host, a
  review step's findings or the person (DEV-200).
- 1 Dec 2026: Trello signs in by OAuth 2.0 with PKCE, through Althar's own
  app (a public, non-Power-Up client), where a build has its id; the
  Power-Up key and token stay beside it, and alone without one.
- 28 Nov 2026: a lead merges and tags on the person's word in its own
  thread, through the coordinator's tool, errand and line, and the errands it
  keeps wake it, not the coordinator (#556's coordinator-only merge removed).
- 26 Nov 2026: a connection's check asks each repository a project's work is
  pushed to (a fork's own, never the one it came from) git's own first
  question of a push (the receive-pack advertisement, which writes nothing),
  and keeps each repository's own outcome, so a token that may only read
  there, or was made for another owner, says so when the host is connected and
  on that project's card, not on a task's last step. A push that opens a pull
  request and is refused for its sign-in says whose sign-in, for which
  repository, and what puts it right, claiming only what the host said (a
  bare 403 is said as a refusal; the account's own read-only role as a role),
  with the code hosts before Try again, never git's own line.
- 25 Nov 2026: a trusted review bot's findings take rounds from the project's review budget, and out of them wait for the person's answer in Needs you; a push is a round, so two bots on one push spend one; a finding the lead already took isn't sent again, and every trusted bot's findings go to the lead in one turn; a round is charged once the lead has them, one message is one delivery however often it is asked for, a bot turned off meanwhile has its held findings ignored, and a hold is the person's to answer in Needs you whatever phase its task is in (DEV-265, [review and triage bots](#review-and-triage-bots)).
- 20 Nov 2026: tasks can attach to and publish to a contributor's fork on
  GitHub and GitLab when the author allows maintainer edits (DEV-170).
- 12 Nov 2026: the lead and coordinator gain complete discussion pages,
  Linear resources, relationships and attachments, review controls and
  broader PR search. `code_host_api` and `tracker_api` provide authenticated
  fallbacks with asked-for writes and receipts; [architecture
  06](../architecture/06-integrations-and-skills.md#authenticated-api-fallbacks)
  records their bounds and protected families.
- 8 Nov 2026: written from the ADRs under Replaces.
- 8 Nov 2026: the limits sweep (#696) built: agents carry the person's own sign-in, and `gh` and `glab` are read as git is.
- 9 Nov 2026: what a turn the person's words began after the plan commits holds the branch for Ship (a task is a conversation plus parts, [tasks](tasks.md#changing-parts)).
- 10 Nov 2026: commits made by hand hold the branch too; Merge with commits not shipped offers Review and merge or Merge now (a task is a conversation plus parts, [tasks](tasks.md#changing-parts)).
- 16 Nov 2026: Ship takes a route, review or not and as far as push, ready or merged, named on its button and explained on hover; it replaces Review and merge and Merge now on the card, and a merge waits for the checks main requires.
- 10 Nov 2026: a task follows several pull requests at once, one for each change; stacks hold, ship, merge and retarget from the bottom up, and a pull request opened outside Althar from a change's own branch is that change's (a task is a conversation plus parts, [tasks](tasks.md#a-task-holds-as-many-changes-as-it-needs)).
- 12 Nov 2026: review and triage bots (DEV-205) built: the person trusts each in the project's settings, off by default; a trusted bot's words reach the lead as findings quoted as data, never obeyed.
