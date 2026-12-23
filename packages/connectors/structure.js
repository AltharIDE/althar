/*
 * The package's structure table (lint/tables.js): the files allowed at the root of src/, each an entry point, and the
 * folders its code lives in, each with what it holds.
 */
export const structure = {
  root: 'packages/connectors/src',
  file: 'packages/connectors/structure.js',
  entries: [
    {
      path: 'index.ts',
      purpose: "The package's main entry: the two models, every product and its adapter, sign-in, checks and a service's own API",
    },
  ],
  folders: [
    {
      path: 'http',
      purpose: "Calls to a service's API: signed per call, bounded in time, answers checked, GETs cached by ETag, and why a call failed",
    },
    {
      path: 'credentials',
      purpose: 'What signs Althar in to a service, and signing in without a secret: the device flow, OAuth with PKCE, refreshing',
    },
    { path: 'model', purpose: 'The two models, code host and tracker, their data and capabilities, and what a code host does its own way' },
    { path: 'checks', purpose: 'What a connection can do, as its service says, and how a check asks' },
    {
      path: 'codeHosts',
      purpose:
        'What every code host shares: releases, bringing a branch up to date in a copy, reviews where the host has its own, and who a comment mentions or made a commit',
    },
    { path: 'codeHosts/github', purpose: 'GitHub and GitHub Enterprise Server, its releases and what it requires before a merge' },
    { path: 'codeHosts/gitlab', purpose: 'GitLab, its releases and merge rules' },
    { path: 'codeHosts/bitbucket', purpose: 'Bitbucket Cloud and Data Center, their releases and merge rules' },
    { path: 'trackers', purpose: "What each tracker can find and change, from its adapter's capabilities" },
    { path: 'trackers/jira', purpose: "Jira Cloud and Data Center, and Jira's text to Markdown and back" },
    { path: 'trackers/linear', purpose: 'Linear, its workspace resources and signed uploads' },
    { path: 'trackers/clickup', purpose: 'ClickUp' },
    { path: 'trackers/trello', purpose: 'Trello' },
    {
      path: 'products',
      purpose:
        "Every product: its name, service, sign-in, adapter and check; which product answers at a company's address; which host a remote or a link is on",
    },
    {
      path: 'serviceApi',
      purpose:
        "A service's own API, beyond the model: any call by its path, bounded and without credential-bearing redirects, an issue's whole discussion and its attachments",
    },
    { path: 'testing', purpose: 'The fake service, several fakes by token, and its releases (the `./testing` entry)' },
  ],
}
