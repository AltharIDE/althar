# Integrations plan

> **Temporary.** The plan for building code hosts and trackers, not
> architecture: that is [06](../architecture/06-integrations-and-skills.md)
> and [ADR-011](../decisions/code-hosts.md#connectors).
> Delete this file when the last step ships, and move anything that lasted
> into the architecture docs.

Decided with the user on 1 October 2026.

## Goal

From the desktop app:

1. Connect GitHub and Linear (later GitLab, Jira, Bitbucket, Trello and ClickUp).
2. Paste an issue's link to the coordinator: it unfurls, and the task the
   coordinator drafts comes from it. Or start a task from one of your issues.
3. The plan ends with a draft pull request. Althar pushes the branch and
   opens it, with the issue's key in its title.
4. The task listens to its pull request. Comments, reviews and checks arrive
   in its thread. People's comments and failed checks reach the lead, which
   answers on the pull request or changes the code.
5. A ready task shows its pull request, its checks and its size. Marking it
   ready and merging stay with you.

Built to the product standard
([ADR-008](../decisions/foundations.md#recorded-facts-are-complete-behaviour-may-start-simple)).

## Order

One pull request each:

1. **GitHub and Linear, and GitHub's issues.**
   - The connectors package: both models, the GitHub and Linear adapters,
     the fakes, and the contract suites.
   - Connections: device flow, PKCE and pasted tokens, sealed by the app.
   - The Draft PR step, and listening.
   - Agents' tools, and the rules for `gh` and `glab`.
   - Issues unfurled and tasks from issues.
   - The Connections panel and the accept card.
   - Built on the `integrations` branch. Not yet run against real
     accounts: Althar's GitHub App and Linear app aren't registered, so
     both take pasted tokens until they are.
2. **GitLab,** hosted and self-managed, with its issues.
   - The adapter: merge requests, drafts by their title, merging at the head
     the person saw, the head pipeline's jobs and their logs, threads and
     approvals, and its issues. Who can write to a project is asked of its
     members, since GitLab's comments don't say.
   - Nothing else changed: the runtime and the app offer any product with an
     adapter. Not yet run against a real account; its reads were tried
     against public projects on gitlab.com.
3. **Jira,** Cloud and Data Center.
   - Built on the `connectors/jira` branch: the tracker for both editions,
     with Cloud's Atlassian Document Format and Data Center's wiki markup
     read as Markdown and written back for comments. A Cloud token with
     scopes goes through Atlassian's gateway.
   - Reading issues checked against public instances (Hibernate's Jira
     Cloud, Apache's Data Center), anonymously. Not yet run against real
     accounts: commenting, linking and listing the person's own issues need
     one.
4. **Bitbucket,** Cloud and Data Center, and **Trello.**
   - Trello is built on its own, ahead of Bitbucket (`connectors/trello`):
     a card's status is its list, and it takes the person's own Power-Up
     key with a token made for it.
   - Bitbucket's adapters, one for each, as they are two APIs: pull requests
     and drafts, merging the way the repository chose at the head the person
     saw, the head's statuses and Pipelines' step logs, threads, approvals
     and requested changes (Data Center's "needs work"), and on Cloud each
     pull request's size. Who can write is asked: Data Center searches its
     users by the repository's permission; Cloud tells only an admin, so its
     workspace's members count.
   - The runtime keeps a repository's path as its host names it, since a
     Data Center remote has `scm/` in front. Not yet run against a real
     account: Cloud's reads were tried against public repositories on
     bitbucket.org; Data Center has no public instance, so its answers follow
     its reference.

5. **ClickUp.**
   - The tracker over ClickUp's v2 API, with a personal token pasted: its
     OAuth needs a client secret, which a desktop app can't keep. A task by
     its id or its workspace's custom id; a list is where a task is filed,
     its statuses read by type, then name. A pull request is linked by a
     comment on the task, which the project's "Link pull requests on their
     issues" turns off. Its task types, sprint points (as the estimate) and
     subtasks are read and set; a subtask is never taken out of its parent.
   - Not yet run against a real account: its answers follow ClickUp's API
     reference, and `bun run test:real` takes `ALTHAR_CLICKUP_TOKEN` and
     `ALTHAR_CLICKUP_TASK`.

## For now

- **One status move.** The key goes in the branch and the pull request's
  title; the issue moves to In Progress as its task's first step starts, on
  Linear, Jira, Trello and ClickUp, unless the project's rules say not to. In review
  and done are left alone ([open question](../open-questions.md)).
- **Polling** every 30 seconds while a task listens, and on demand; no
  webhooks.
- **Marking ready and merging** are the person's.
- **The apps Althar signs in with** (its GitHub App, its Linear OAuth app,
  its GitLab application and its Trello app's OAuth 2.0 client) are
  registered by the maintainers. Their public ids are build configuration.
  Until one is registered, its service takes a pasted token; Trello's goes
  with the API key of a Power-Up the person makes.

## Done when

- The goal above runs, end to end, against the fakes in CI and against real
  accounts on demand.
- Each adapter passes its model's contract suite.
- A restart while a pull request is being opened neither loses it nor opens
  two.
