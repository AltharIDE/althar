# @althar/connectors — Architecture

The code host and tracker connectors of [docs/architecture/06](../../docs/architecture/06-integrations-and-skills.md). The repository's [ARCHITECTURE.md](../../ARCHITECTURE.md) sets the general engineering target.

- **Owner:** Repository maintainers
- **Consumers:** the runtime, which holds connections, keeps tokens sealed by the app, records every outward action with its receipt, and listens.
- **Dependency direction:** depends on `effect` and GraphQL's parser. It records nothing and stores no secret; persistence and secrets are the runtime's.

## What it holds

`src/` holds the package's entry, `index.ts`, and its code in folders by what it is ([structure.js](structure.js) names them), from the bottom: calls over HTTP (`http/`), what signs Althar in (`credentials/`), the two models (`model/`) and how a connection is checked (`checks/`); each code host in `codeHosts/` and each tracker in `trackers/`, with what they share at the top of each; over them, every product (`products/`) and what a lead reaches of a service beyond the model (`serviceApi/`); and the fake service (`testing/`, the `./testing` entry). GitLab's and Bitbucket's adapters import GitHub's, and `trackers/trackers.ts` the trackers and the code hosts that are trackers too; nothing imports back up.

| Module | What it does |
| --- | --- |
| `http/http.ts` | Calls to a service's API: signed in per call, bounded in time, answers checked, failures classified, GETs cached by ETag |
| `credentials/signIn.ts` | The device flow and OAuth with PKCE, and refreshing a token |
| `model/model.ts` | The two models: code host and tracker, their data and their capabilities, and what a code host does its own way (`Hosting`) |
| `checks/access.ts` | What a connection can do, as its service says: the check's lines, each ok, no or unknown, with why and where it is put right |
| `checks/probe.ts` | How a check asks: reads with the connection's credential, bounded in time, an answer kept whatever its status, never failing |
| `codeHosts/releases.ts`, `codeHosts/*/*Releases.ts` | Releases on each code host: tags, a release published as the host does, the runs on a tag with what each waits on, approving them, running failed jobs again. [RELEASES.md](RELEASES.md) says what each host can and can't do, and the docs relied on |
| `codeHosts/hostReviews.ts` | GitLab and Bitbucket review summaries, inline comments and native verdicts, commit checks and explicit uncertain outcomes after partial writes |
| `codeHosts/github/github.ts` | GitHub and GitHub Enterprise Server: a code host over REST (GraphQL where REST can't), and a tracker of its issues. Each adapter's file holds its product's check too |
| `codeHosts/gitlab/gitlab.ts` | GitLab, on gitlab.com or a company's own server: a code host of merge requests over REST, and a tracker of its issues |
| `codeHosts/bitbucket/bitbucketCloud.ts` | Bitbucket Cloud: a code host of pull requests over REST, with Pipelines' step logs |
| `codeHosts/bitbucket/bitbucketDataCenter.ts` | Bitbucket Data Center, on a company's own server: a code host of pull requests over REST |
| `trackers/linear/linear.ts` | Linear, a tracker, over GraphQL |
| `trackers/linear/linearResources.ts`, `linearUpload.ts` | Linear workspace resources and relationships; signed attachment uploads without sending the account credential to storage |
| `trackers/jira/jira.ts` | Jira Cloud and Jira Data Center, a tracker each, over REST: version 3 on Cloud, version 2 on Data Center |
| `trackers/jira/jiraText.ts` | Jira's text to Markdown and back: Cloud's Atlassian Document Format, Data Center's wiki markup |
| `trackers/trello/trello.ts` | Trello, a tracker, over REST: a card by its short link, its list as its status |
| `trackers/clickup/clickup.ts` | ClickUp, a tracker, over REST (v2): a task by its id or custom id, a list's statuses read by type, a pull request linked by a comment |
| `products/products.ts` | Every product: its name, hosted service, whether it runs self-hosted, how a person signs in, where its tokens are made, its adapter and its check |
| `products/servers.ts` | Which product answers at a company's own address, asked without signing in |
| `products/links.ts` | Which host a git remote is on, and what a pasted link points at |
| `serviceApi/api.ts` | Authenticated API fallbacks: relative paths, Jira core/Agile/service-desk namespaces, GraphQL operation parsing, protected families, bounded responses and explicit continuation; no credential-bearing redirects |
| `serviceApi/issueDiscussion.ts` | Unabridged discussion pages and comment edits on every tracker, with Linear and GitLab native replies |
| `serviceApi/issueAttachments.ts` | Multipart Jira/Trello issue uploads and linked GitHub/GitLab uploads, bounded to 5 MiB; Linear delegates to its signed upload |
| `testing/` | The fake service: a code host and tracker in memory that a test acts on as other people |

## Principles

- **The models come before the adapters.** Both were laid against all six products before the first adapter; ClickUp, added later, fit them unchanged. A field only one product fills is a capability, or that product's own business.
- **What differs between hosts is the adapter's to say, not the runtime's to tell by name.** A code host's adapter says what its connection can do (`capabilities`) and what its product does its own way (`Hosting`, on every host it makes and on `products`): its words, the ref a change's head is kept at, its limits, what of the model it does otherwise, and the calls Althar makes of its API past the model, built as it takes them and sent through the connection's `ServiceApi`. A tracker says whether its issues are a repository's (`repositories`) and why it can't set a field (`gaps`). The fake takes its product's `Hosting`, so the runtime's tests send what each adapter builds.
- **A service's own words reach the screen; its shapes don't.** Changes, checks, reviews, comments and issues are the model's; the adapter converts, including text to Markdown.
- **Every answer is read through a schema.** An answer that doesn't fit fails as `invalid_response`, never as a wrong value downstream.
- **Cheap "anything new?".** A GET can be cached by its ETag, so polling an unchanged pull request costs GitHub's rate limit nothing; activity reads from a cursor.
- **No secret of Althar's.** Sign-in is the device flow or PKCE, which need none; anything else is a token the person pastes (on Trello, without Althar's app, with their own Power-Up's API key). Credentials are asked for per call, never logged, and never put in a URL.
- **Idempotent where the service isn't.** Opening a change first finds one already open from its branch; a link is attached to a Trello card once.
- **A check only reads.** What a connection can do is asked with GETs and GraphQL queries, and a refusal is itself an answer. What only a write would show is said to be unknown, never guessed.

## Checks

- `bun run check`: format, type-aware lint and type checks.
- `bun run test:coverage`: the contracts (`tests/contract.json`, data the Rust runs too, by `tests/contract.ts`) against the fake and every adapter, each over a small service of its product (`tests/services/`), and each adapter against recorded answers, gated at 90% of lines and branches. `src/testing` is test tooling and not counted.
- `bun run test:real`: the same contracts against real accounts. It never runs in CI, since it needs tokens and writes to the services.

## Gaps

- **GitLab's checks** are its own pipelines' jobs, and a child or downstream pipeline as one check, beside the commit statuses a CI service outside GitLab posts: a pipeline job that is also among them is read once.
- **GitLab's issues** are open or closed: the statuses of its paid tiers aren't read.
- **Moving an issue to In Progress** (`start`) is Linear's, Jira's and Trello's. Linear takes the team's `started` state with the lowest position; Jira takes the first transition available now into the In Progress category, and one whose screen requires a field is refused by Jira, and fails; Trello puts the card at the top of its board's first open list named Doing or In progress (one for review, testing or what is blocked reads as started too, but isn't where work starts), and fails on a board with none. GitHub's and GitLab's issues are open or closed, so their `start` leaves the issue as it is (`capabilities.starts` is false). An issue already started, done or cancelled is never moved, and nothing is asked of the service for it. Linear's sign-in already asks for `write`, a Jira token carries the person's own permissions (the check reads `TRANSITION_ISSUES`), and a Trello token made for Althar writes (the check reads its `write`, or Althar's app's `write:board:trello` scope), so no connection needs signing in again.
- **Trello's statuses** are read from its lists' names (Done, Doing, Backlog, Won't do and the like). A board whose lists are named otherwise reads as to do until its lists can be mapped.
- **Jira's text** converts what issues and Althar's comments hold. Anything rarer (an attachment, a colour, a smart link's card) keeps its text, or its name, and no more. Quotes, lists and emphasis nested more than sixteen deep are read as text, so that converting takes time in proportion to the text, however odd it is.
- **Bitbucket Cloud merges what the branch holds:** its API takes no head to merge at, so the adapter checks the head the person saw just before, and a push in the moment between would be merged. Data Center's pull request version closes that gap.
- **Bitbucket Cloud's write access** is membership of the repository's workspace: Bitbucket tells only an admin who can write to a repository. A token without `read:workspace` can't read membership either: everyone then counts as an outsider, and the log says so once.
- **Bitbucket Data Center's checks** are build statuses, from the list Data Center deprecated in 7.14 and still serves, as nothing else lists a commit's. Code Insights reports aren't read, and a build's log is its build server's.
- **Releasing** hasn't run against a live host yet: [RELEASES.md](RELEASES.md#not-yet-confirmed-against-a-live-host) lists what comes from the docs alone.
- **Bitbucket Data Center before 8.18** has no drafts: a draft opens ready.
- **Listening to Bitbucket Cloud** asks several things a turn, each by ETag; whether an unchanged answer counts against its hourly limit isn't documented.
- **A Bitbucket Cloud API token is made with scopes** (`read:user`, `read:workspace`, `read:repository`, `write:repository`, `read:pullrequest`, `write:pullrequest` and `read:pipeline`, all `:bitbucket`); the Connections panel links to where it is made but doesn't list them.
- **Where issues can be filed** is read page by page, up to ten pages: GitHub's and GitLab's repositories, Jira Cloud's projects and Linear's teams (Data Center's projects and Trello's boards come whole). An issue the tracker took is never reported as not filed: where reading it back fails (Jira, Trello), `create` returns what it knows.
- **Pagination** follows a list a hundred at a time, up to ten pages, then logs that the rest was left unread: GitHub's comments since a cursor, reviews and checks, and GitLab's commit statuses. Bitbucket reads ten pages of comments, activity and a diff's stat, and Cloud the first hundred statuses.
- **Reviewing a change Althar didn't open** works on all four code hosts (`capabilities.reviews`). Reads include author membership, fork and target commit. GitLab uses diff versions for inline positions, SHA-bound approvals and its `mergeRequestRequestChanges` mutation; older servers or permissions can refuse that mutation. Bitbucket Data Center binds a participant verdict with `lastReviewedCommit`; Cloud has no equivalent atomic head condition, so its head is checked before and after posting, with a move reported as uncertain. A failure after comments were posted is uncertain and must not replay the review.
- **Pictures in a conversation** (`capabilities.pictures`, ADR-077) are GitHub's and GitLab's. GitHub takes them through the uploads endpoint its own CLI attaches with (`uploads.<host>/user-attachments/assets`), not one its REST documentation lists, and only on github.com and ghe.com tenants: Enterprise Server takes none. An upload can't be taken back. Bitbucket Cloud and Data Center have no API for one, so a comment there can't show a picture Althar uploads; editing a comment (`editComment`) comes with pictures, and is GitHub's and GitLab's too.
- **Webhooks** aren't here: listening polls until Althar has a cloud.
- **A fine-grained GitHub token's writes** can't be read: pushing, opening pull requests and commenting read as unknown, and only a refused read of the same permission says no. GitHub gives such tokens no check runs: the adapter reads a commit's statuses alone, and the check links to a classic token's page. A classic token needs `repo`: `public_repo` isn't taken for it, and `workflow`, which a push changing a workflow needs, isn't checked.
- **Bitbucket Cloud says a token's scopes only as it refuses one.** Where nothing Althar needs was refused, the check reads them from a refusal of a workspace's webhooks; a token given every scope, or a workspace that refuses for another reason, leaves them unsaid, and opening pull requests unknown.
- **Bitbucket Data Center's HTTP access tokens** don't say their own permission: only an account that can't write to a repository, and so no token of it, is certain. Pushing and merging otherwise read as unknown.
- **A Linear API key's permissions** aren't said: commenting and moving issues read as unknown, except with Althar's own sign-in, which asks to read and write.
- **Filing an issue isn't checked before it is asked for.** A Jira account's Create Issues permission, a fine-grained GitHub token's Issues permission, and the GitHub App's Issues: Read and write (set on the app, not here) are found out when an issue is filed, and a refusal reaches the card in the service's words. Labels a tracker has no name for are left off, except where the host makes them itself (GitHub, GitLab).
- **Trello's tokens** made for a Power-Up key are read together by their name, Althar: where several differ in what they may write, which is this one isn't said, and writing reads as unknown. An OAuth 2.0 token of Althar's app can't be asked about at all: what it may write is the scopes Atlassian said it gave as it handed the token over, kept with the token; where none were said, writing reads as unknown.
- **Jira's permissions** are the account's in any project, not in the one Althar works in.
- **ClickUp's answers** follow its API reference (v2), checked against developer.clickup.com on 17 November 2026: the adapter hasn't run against a real account yet. Taking a task's priority, due date or sprint points off sends `null`, which the reference doesn't document for an update. Its comments are plain text, so Markdown goes as it is written; a description is read and written as Markdown.
- **ClickUp has no search by words** in its v2 API: a list's or each workspace's tasks are read newest change first, ten pages of a hundred, and Althar narrows by words, status, assignee and priority after. A task changed longer ago than that is found by its key.
- **ClickUp links a pull request by a comment,** since a task has no link to attach: one already among its hundred latest comments is left as it is. A project's "Link pull requests on their issues" turns it off.
- **ClickUp's estimate is its sprint points** (`points`), where the task's space has them on; a value off the workspace's scale is refused in ClickUp's words, said as such. Time estimates aren't read.
- **ClickUp's task types** are read by the workspace's names for them (`/team/{id}/custom_item`), at most every five minutes; ClickUp's own Task is a task with none. Where a plan has no task types, a task's type is left unsaid; so is one read from a workspace's task list, whose answer doesn't carry it.
- **A ClickUp subtask's parent** is read with the task where one task is read, and where its parent is among the tasks a search read; elsewhere it is left unsaid. A task is made a subtask, or moved to another parent, or filed as one on its parent's list (ClickUp's docs say a subtask is filed there, and Althar says so before filing elsewhere), but never taken out of its parent: the docs say a subtask can't be made a task again.
- **ClickUp's sprints and custom fields** aren't read or set yet: a sprint is a list in a folder the API doesn't mark as sprints. A custom task id is read by asking each of the account's workspaces in turn, where its link doesn't say which.
- **A ClickUp personal token** acts as its person in every workspace they're in, and ClickUp doesn't say what they may do: commenting and moving tasks read as unknown.
- **ClickUp's rate limit** is a hundred calls a minute a token on most plans, so a batch of changes waits 600 ms between tasks.
