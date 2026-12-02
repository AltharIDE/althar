# @althar/connectors after the move

Each code host and tracker in a folder of its own, under what they all stand on: calls over HTTP, credentials, the two models and the checks of a connection; and over them, the table of products and what a lead reaches of a service beyond the model. `src/` keeps `index.ts`; `testing/` (the `./testing` entry, the fake service) stays. Tests mirror the folders; `contract.ts` and `contract.fake.test.ts` (the model's contract, run on the fake here and on real accounts in `tests/real/`), `stub.ts`, `tests/real/` and `tests/fixtures/` stay at the root of `tests/`.

## Folders

| Folder | What it holds |
| --- | --- |
| `src/http/` | Calls to a service's API: signed per call, bounded in time, answers checked, GETs cached by ETag (`http.ts`), and why a call didn't do what was asked, classified (`errors.ts`) |
| `src/credentials/` | What signs Althar in to a service (`credential.ts`), and signing in without a secret: the device flow, OAuth with PKCE, refreshing (`signIn.ts`) |
| `src/model/` | The two models, code host and tracker, their data and capabilities, and what a code host does its own way (`model.ts`) |
| `src/checks/` | What a connection can do, as its service says (`access.ts`), and how a check asks (`probe.ts`) |
| `src/codeHosts/` | What every code host shares: releases (`releases.ts`), bringing a branch up to date in a copy (`branchCopy.ts`, `branchUpdate.ts`), and review summaries and verdicts where the host has its own (`hostReviews.ts`) |
| `src/codeHosts/github/` | GitHub and GitHub Enterprise Server (`github.ts`), its releases (`githubReleases.ts`) and what it requires before a merge (`githubRules.ts`) |
| `src/codeHosts/gitlab/` | GitLab (`gitlab.ts`), its releases and merge rules (`gitlabReleases.ts`, `gitlabRules.ts`) |
| `src/codeHosts/bitbucket/` | Bitbucket Cloud and Data Center (`bitbucketCloud.ts`, `bitbucketDataCenter.ts`), their releases (`bitbucketCloudReleases.ts`, `bitbucketDataCenterReleases.ts`) and merge rules (`bitbucketRules.ts`) |
| `src/trackers/` | What each tracker can find and change, from its adapter's capabilities (`trackers.ts`) |
| `src/trackers/jira/` | Jira Cloud and Data Center (`jira.ts`), and Jira's text to Markdown and back (`jiraText.ts`) |
| `src/trackers/linear/` | Linear (`linear.ts`), its workspace resources (`linearResources.ts`) and signed uploads (`linearUpload.ts`) |
| `src/trackers/clickup/` | ClickUp (`clickup.ts`) |
| `src/trackers/trello/` | Trello (`trello.ts`) |
| `src/products/` | Every product: its name, service, sign-in, adapter and check (`products.ts`), which product answers at a company's address (`servers.ts`), and which host a remote or a pasted link is on (`links.ts`) |
| `src/serviceApi/` | A service's own API, beyond the model: any call by its path, bounded and without credential-bearing redirects (`api.ts`), an issue's whole discussion (`issueDiscussion.ts`) and its attachments (`issueAttachments.ts`) |
| `src/testing/` | The fake service (`fakeService.ts`), several fakes by token (`byToken.ts`), the fake's releases (`fakeReleases.ts`) |

From the bottom: `http`, `credentials`, `model`, `checks`, then `codeHosts` and its hosts and `trackers` and theirs, then `products` and `serviceApi`. GitLab's and Bitbucket's adapters import GitHub's (as they do today), and `trackers.ts` imports the trackers and the two code hosts that are trackers too; nothing imports back up.

## Renames

Case change only: `testing/FakeService.ts` → `testing/fakeService.ts`.

## Judgment calls

- `api.ts` is not with `http.ts`: it uploads through `issueAttachments.ts`, which imports the GitHub and GitLab adapters, which import `http.ts`; beside `http.ts` it would close a cycle of folders. It goes with the discussion and attachments it serves, over the adapters.
- `access.ts` and `probe.ts` are apart from `products.ts`: every adapter's check imports them, while `products.ts` imports every adapter.
- `links.ts` and `servers.ts` sit with `products.ts`: each answers which product something is, without signing in.
- `releases.ts` and the branch and review modules sit directly in `codeHosts/`, beside the hosts' folders, as what they share; `trackers.ts` likewise in `trackers/`.
- Tests named for a host (`bitbucket.test.ts`, `*Answers.test.ts`) mirror that host's folder; `hosting.test.ts` and `issueQuery.test.ts` check the model's shapes and mirror `model/`; `jiraTexts.ts`, the texts only the Jira tests read, moves with them to `tests/trackers/jira/`.

## Checks

Every file placed once, no two at one place, no folder over 20, names as the rule says, tests in folders `src/` has, no cycle between folders.

## Paths named elsewhere

- `vite.config.ts` takes `tests/*.test.ts`: it becomes `tests/**/*.test.ts`, leaving out `tests/real/**`, which `vite.real.config.ts` runs by hand.
- `tests/githubAnswers.test.ts` reads `new URL('fixtures/pull-444-queued.json', import.meta.url)`: from `tests/codeHosts/github/` it is `../../fixtures/…`.
- `lint/hosts.js` names `packages/connectors/src/model.ts`.
- `packages/runtime/tests/integrationHostTools.test.ts` names `tests/hosting.test.ts`; `packages/testing/durations.json` keys the tests by their paths.
- AGENTS.md and RELEASES.md name a path each.
