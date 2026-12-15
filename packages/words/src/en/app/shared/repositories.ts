/* Repositories and the code hosts they are on (shared/repositories). */

/** A code host’s repositories, as project setup lists them (shared/repositories/hostRepositories.ts). */
const hostRepositories = {
  /** What a host calls one of them: GitLab says project. */
  project: 'project',
  repository: 'repository',
  /* How a host is connected. */
  browser: 'In your browser',
  atlassianToken: 'With an Atlassian API token',
  token: 'With a token',
  /** Where a repository already is: this computer. */
  onDevice: (device: string) => `On ${device}`,
}

/** What a host calls a change (shared/repositories/remotes.ts). */
const remotes = {
  mergeRequests: 'merge requests',
  pullRequests: 'pull requests',
}

export const repositories = { hostRepositories, remotes }
