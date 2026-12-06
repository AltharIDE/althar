import { Effect } from 'effect'

import type { Access } from '../checks/access'
import { accessBitbucketCloud, BITBUCKET_CLOUD_HOSTING, makeBitbucketCloud } from '../codeHosts/bitbucket/bitbucketCloud'
import { accessBitbucketDataCenter, BITBUCKET_DC_HOSTING, makeBitbucketDataCenter } from '../codeHosts/bitbucket/bitbucketDataCenter'
import type { AdapterOptions, Credential } from '../credentials/credential'
import { type Fetch, withoutTrailingSlashes } from '../http/http'
import { accessGitHub, classicTokenPage, GITHUB_HOSTING, makeGitHub } from '../codeHosts/github/github'
import { accessGitLab, GITLAB_HOSTING, makeGitLab } from '../codeHosts/gitlab/gitlab'
import { accessJira, makeJiraCloud, makeJiraDataCenter, siteOf } from '../trackers/jira/jira'
import { accessLinear, makeLinear } from '../trackers/linear/linear'
import type { KnownHosts } from './links'
import type { CodeHost, Hosting, Product, Service, Tracker } from '../model/model'
import { jiraCloudSiteOf } from './servers'
import { accessTrello, makeTrello, TRELLO_SCOPES } from '../trackers/trello/trello'
import { accessClickUp, makeClickUp } from '../trackers/clickup/clickup'

/*
 * Every product Althar connects to: its name, where its hosted service
 * is, whether it runs on people's own servers, how a person signs in to it
 * (docs/architecture/06, "Signing in"), and its adapter, once there is one.
 * A product without an adapter is listed so the model stays honest about
 * all six, but nothing offers it yet.
 */

export interface ProductInfo {
  readonly product: Product
  /** The service it is an edition of, as the person connects it: Bitbucket for Bitbucket Cloud and Data Center alike. */
  readonly service: Service
  readonly name: string
  /** It hosts code, and changes to it. */
  readonly host: boolean
  /** It tracks issues. */
  readonly tracker: boolean
  /** The hosted service; null for a product that only runs on people's own servers. */
  readonly hosted: { readonly webUrl: string; readonly apiUrl: string } | null
  /** An instance on a company's own server can be connected, by its address. */
  readonly selfHosted: boolean
  /**
   * A sign-in reaches one workspace of it, and another is connected beside
   * it, each told apart by its account's workspace (ADR-059): Linear's.
   */
  readonly workspaces?: boolean
  /** An instance's API root, from its address. */
  readonly apiFor: (webUrl: string) => string
  /**
   * An instance's API root where its address alone can't say, asked of it as
   * a connection is made: a Jira Cloud site on its own domain answers its API
   * at its atlassian.net address. Asked without signing in.
   */
  readonly apiAt?: (fetch: Fetch, webUrl: string) => Effect.Effect<string>
  /** The address a connection keeps, from what the person typed, where the product says more than trimming it. */
  readonly address?: (typed: string) => string
  /**
   * The browser sign-in it gives a desktop app without a secret: a code the
   * person types on its page, or a page they approve that comes back here.
   * Each needs Althar's app registered with the service; until it is, the
   * product takes a pasted token.
   */
  readonly browser:
    | {
        readonly kind: 'device'
        readonly codeUrl: (webUrl: string) => string
        readonly tokenUrl: (webUrl: string) => string
        readonly scope?: string
      }
    | {
        readonly kind: 'pkce'
        readonly authorizeUrl: string
        readonly tokenUrl: string
        readonly scope: string
      }
    | null
  /**
   * A pasted token: how it is sent, what goes with it (the account's email,
   * or the API key it was made for), where the person makes one (filled in,
   * where the service's page takes it), where their tokens are listed to
   * change one, and what its tokens start with, to notice one on the
   * clipboard. With an API key, where a token is made for the key typed
   * (`{key}` in its place), and what the key is checked against before it is
   * sent: the first pattern it matches says what is wrong with it.
   */
  readonly token: {
    readonly kind: Credential['kind']
    readonly needs: 'email' | 'key' | null
    readonly page: (webUrl: string, made: TokenMade) => string
    readonly settings: (webUrl: string) => string
    readonly prefixes: ReadonlyArray<string>
    readonly helpForKey?: string
    readonly keyChecks?: ReadonlyArray<{ readonly pattern: string; readonly says: string }>
  }
  /**
   * How long a batch of issue changes waits between one issue and the next,
   * in milliseconds, where the service limits writes so; absent where a batch
   * goes at once.
   */
  readonly paced?: number
  /** What it does its own way as a code host, the same on every connection to it (`Hosting`); null for a tracker alone. */
  readonly hosting: Hosting | null
  /** Its adapter, once built. */
  readonly make: ((options: AdapterOptions) => { readonly host?: CodeHost; readonly tracker?: Tracker }) | null
  /** What a connection to it can do, asked of the service; null where nothing is asked beyond who it signs in as. */
  readonly access: Access | null
}

/** What a token page is filled in with, where it takes it: the token's name, and the owner of the repositories it is for. */
export interface TokenMade {
  readonly name: string
  readonly owner?: string
}

/** What a token Althar asks for says it is for, on the pages that take a description. */
const PURPOSE = 'Althar pushes task branches, opens their pull requests and reads their checks.'

/**
 * GitHub's page for a fine-grained token, filled in: its name, what it is
 * for, the owner of the repositories, 90 days, and the permissions Althar
 * uses (docs.github.com, "Pre-filling fine-grained personal access token
 * details using URL parameters"). Which repositories can't be filled in;
 * the person picks them. Fine-grained tokens get no Checks permission.
 */
const fineGrained = (webUrl: string, made: TokenMade) => {
  const query = new URLSearchParams({
    name: made.name.slice(0, 40),
    description: PURPOSE,
    ...(made.owner === undefined ? {} : { target_name: made.owner }),
    expires_in: '90',
    contents: 'write',
    pull_requests: 'write',
    issues: 'write',
    statuses: 'read',
    actions: 'read',
    workflows: 'write',
  })
  return `${trimmed(webUrl)}/settings/personal-access-tokens/new?${query.toString()}`
}

/** GitHub's page for a classic token, filled in, which its adapter keeps: a check links to it too. */
export { classicTokenPage }

const trimmed = withoutTrailingSlashes

/** Where an Atlassian account's API tokens are made and listed, for Jira Cloud and Bitbucket Cloud alike. */
const ATLASSIAN_TOKENS = 'https://id.atlassian.com/manage-profile/security/api-tokens'

/** A Jira Data Center account's personal access tokens. */
const jiraTokens = (webUrl: string) =>
  `${trimmed(webUrl)}/secure/ViewProfile.jspa?selectedTab=com.atlassian.pats.pats-plugin:jira-user-personal-access-tokens`

export const products: Readonly<Record<Product, ProductInfo>> = {
  github: {
    product: 'github',
    service: 'github',
    name: 'GitHub',
    host: true,
    tracker: true,
    hosted: { webUrl: 'https://github.com', apiUrl: 'https://api.github.com' },
    selfHosted: true,
    apiFor: (webUrl) => (trimmed(webUrl) === 'https://github.com' ? 'https://api.github.com' : `${trimmed(webUrl)}/api/v3`),
    browser: {
      kind: 'device',
      codeUrl: (webUrl) => `${trimmed(webUrl)}/login/device/code`,
      tokenUrl: (webUrl) => `${trimmed(webUrl)}/login/oauth/access_token`,
    },
    token: {
      kind: 'bearer',
      needs: null,
      // A company's own server may predate fine-grained tokens: a classic one there.
      page: (webUrl, made) => (trimmed(webUrl) === 'https://github.com' ? fineGrained(webUrl, made) : classicTokenPage(webUrl)),
      settings: (webUrl) =>
        trimmed(webUrl) === 'https://github.com'
          ? `${trimmed(webUrl)}/settings/personal-access-tokens`
          : `${trimmed(webUrl)}/settings/tokens`,
      prefixes: ['github_pat_', 'ghp_'],
    },
    // GitHub asks a second between writes (its secondary limits).
    paced: 1_000,
    hosting: GITHUB_HOSTING,
    make: (options) => {
      const github = makeGitHub(options)
      return { host: github, tracker: github }
    },
    access: accessGitHub,
  },
  gitlab: {
    product: 'gitlab',
    service: 'gitlab',
    name: 'GitLab',
    host: true,
    tracker: true,
    hosted: { webUrl: 'https://gitlab.com', apiUrl: 'https://gitlab.com/api/v4' },
    selfHosted: true,
    apiFor: (webUrl) => `${trimmed(webUrl)}/api/v4`,
    browser: {
      kind: 'device',
      codeUrl: (webUrl) => `${trimmed(webUrl)}/oauth/authorize_device`,
      tokenUrl: (webUrl) => `${trimmed(webUrl)}/oauth/token`,
      scope: 'api',
    },
    token: {
      kind: 'bearer',
      needs: null,
      // GitLab's page takes a name, a description and scopes (docs.gitlab.com, "Prefill personal access token name and scopes"); `api` covers git over HTTPS too.
      page: (webUrl, made) =>
        `${trimmed(webUrl)}/-/user_settings/personal_access_tokens?${new URLSearchParams({ name: made.name, description: PURPOSE, scopes: 'api' }).toString()}`,
      settings: (webUrl) => `${trimmed(webUrl)}/-/user_settings/personal_access_tokens`,
      prefixes: ['glpat-'],
    },
    hosting: GITLAB_HOSTING,
    make: (options) => {
      const gitlab = makeGitLab(options)
      return { host: gitlab, tracker: gitlab }
    },
    access: accessGitLab,
  },
  bitbucket_cloud: {
    product: 'bitbucket_cloud',
    service: 'bitbucket',
    name: 'Bitbucket',
    host: true,
    tracker: false,
    hosted: { webUrl: 'https://bitbucket.org', apiUrl: 'https://api.bitbucket.org/2.0' },
    selfHosted: false,
    apiFor: () => 'https://api.bitbucket.org/2.0',
    browser: null,
    // Atlassian's page takes nothing filled in: the person names the token and ticks its scopes.
    token: { kind: 'basic', needs: 'email', page: () => ATLASSIAN_TOKENS, settings: () => ATLASSIAN_TOKENS, prefixes: ['ATATT'] },
    hosting: BITBUCKET_CLOUD_HOSTING,
    make: (options) => ({ host: makeBitbucketCloud(options) }),
    access: accessBitbucketCloud,
  },
  bitbucket_dc: {
    product: 'bitbucket_dc',
    service: 'bitbucket',
    name: 'Bitbucket Data Center',
    host: true,
    tracker: false,
    hosted: null,
    selfHosted: true,
    apiFor: (webUrl) => `${trimmed(webUrl)}/rest/api/latest`,
    browser: null,
    token: {
      kind: 'bearer',
      needs: null,
      page: (webUrl) => `${trimmed(webUrl)}/plugins/servlet/access-tokens/manage`,
      settings: (webUrl) => `${trimmed(webUrl)}/plugins/servlet/access-tokens/manage`,
      prefixes: [],
    },
    hosting: BITBUCKET_DC_HOSTING,
    make: (options) => ({ host: makeBitbucketDataCenter(options) }),
    access: accessBitbucketDataCenter,
  },
  linear: {
    product: 'linear',
    service: 'linear',
    name: 'Linear',
    host: false,
    tracker: true,
    hosted: { webUrl: 'https://linear.app', apiUrl: 'https://api.linear.app' },
    selfHosted: false,
    workspaces: true,
    apiFor: () => 'https://api.linear.app',
    browser: {
      kind: 'pkce',
      authorizeUrl: 'https://linear.app/oauth/authorize',
      tokenUrl: 'https://api.linear.app/oauth/token',
      scope: 'read,write',
    },
    token: {
      kind: 'key',
      needs: null,
      page: () => 'https://linear.app/settings/account/security',
      settings: () => 'https://linear.app/settings/account/security',
      prefixes: ['lin_api_'],
    },
    hosting: null,
    make: (options) => ({ tracker: makeLinear(options) }),
    access: accessLinear,
  },
  jira_cloud: {
    product: 'jira_cloud',
    service: 'jira',
    name: 'Jira',
    host: false,
    tracker: true,
    hosted: null,
    selfHosted: false,
    apiFor: (webUrl) => `${siteOf(webUrl)}/rest/api/3`,
    apiAt: (fetch, webUrl) => Effect.map(jiraCloudSiteOf(fetch, siteOf(webUrl)), (site) => `${site}/rest/api/3`),
    // A site is its origin, whatever page of it was pasted.
    address: siteOf,
    browser: null,
    token: { kind: 'basic', needs: 'email', page: () => ATLASSIAN_TOKENS, settings: () => ATLASSIAN_TOKENS, prefixes: ['ATATT'] },
    // Jira Cloud counts calls’ cost a while.
    paced: 100,
    hosting: null,
    make: (options) => ({ tracker: makeJiraCloud(options) }),
    access: accessJira,
  },
  jira_dc: {
    product: 'jira_dc',
    service: 'jira',
    name: 'Jira Data Center',
    host: false,
    tracker: true,
    hosted: null,
    selfHosted: true,
    apiFor: (webUrl) => `${trimmed(webUrl)}/rest/api/2`,
    browser: null,
    token: {
      kind: 'bearer',
      needs: null,
      page: (webUrl) => jiraTokens(webUrl),
      settings: (webUrl) => jiraTokens(webUrl),
      prefixes: [],
    },
    hosting: null,
    make: (options) => ({ tracker: makeJiraDataCenter(options) }),
    access: accessJira,
  },
  trello: {
    product: 'trello',
    service: 'trello',
    name: 'Trello',
    host: false,
    tracker: true,
    hosted: { webUrl: 'https://trello.com', apiUrl: 'https://api.trello.com/1' },
    selfHosted: false,
    apiFor: () => 'https://api.trello.com/1',
    // OAuth 2.0 on Atlassian's sign-in, for Althar's app on Trello: a public client, so no secret, and not a Power-Up, so a
    // sign-in reaches every workspace the person is in. Cards are on boards; the account is a member; a refresh token is
    // given only with offline_access, and each is spent once.
    browser: {
      kind: 'pkce',
      authorizeUrl: 'https://auth.atlassian.com/authorize',
      tokenUrl: 'https://auth.atlassian.com/oauth/token',
      scope: TRELLO_SCOPES.join(' '),
    },
    // Without Althar's app, the person's own Power-Up key, with a token made for it.
    token: {
      kind: 'app',
      needs: 'key',
      page: () => 'https://trello.com/power-ups/admin',
      // A member's tokens, each with the app it was made for, where one is revoked.
      settings: () => 'https://trello.com/my/account',
      prefixes: ['ATTA'],
      // Trello shows the token it makes there, to copy.
      helpForKey: 'https://trello.com/1/authorize?expiration=never&name=Althar&scope=read,write&response_type=token&key={key}',
      keyChecks: [
        // A Power-Up's page shows its secret beside its key.
        { pattern: '^[0-9a-fA-F]{64}$', says: 'That’s the Power-Up’s secret; paste its API key' },
        { pattern: '^(?![0-9a-fA-F]{32}$)', says: 'An API key is 32 characters' },
      ],
    },
    // Trello allows a hundred calls in ten seconds a token.
    paced: 150,
    hosting: null,
    make: (options) => ({ tracker: makeTrello(options) }),
    access: accessTrello,
  },
  clickup: {
    product: 'clickup',
    service: 'clickup',
    name: 'ClickUp',
    host: false,
    tracker: true,
    hosted: { webUrl: 'https://app.clickup.com', apiUrl: 'https://api.clickup.com/api/v2' },
    selfHosted: false,
    apiFor: () => 'https://api.clickup.com/api/v2',
    // ClickUp's OAuth takes a client secret, which a desktop app can't keep: a personal token, pasted.
    browser: null,
    token: {
      kind: 'key',
      needs: null,
      page: () => 'https://app.clickup.com/settings/apps',
      settings: () => 'https://app.clickup.com/settings/apps',
      prefixes: ['pk_'],
    },
    // ClickUp allows a hundred calls a minute on most of its plans.
    paced: 600,
    hosting: null,
    make: (options) => ({ tracker: makeClickUp(options) }),
    access: accessClickUp,
  },
}

/** The address a connection to a product keeps, from what the person typed: without a trailing slash, and as the product says. */
export const addressOf = (info: ProductInfo, typed: string): string => info.address?.(typed) ?? trimmed(typed)

/**
 * A product by its id, as a store or an answer names it: none for one this
 * build doesn't know, as a store a newer Althar wrote can name, so what reads
 * it does as for a product it has nothing to say of.
 */
export const productInfo = (product: string): ProductInfo | undefined => Object.values(products).find((info) => info.product === product)

/** The products Althar can connect to now: those with an adapter. */
export const available = (): ReadonlyArray<ProductInfo> => Object.values(products).filter((info) => info.make !== null)

/** The hosts of these products' hosted services, for reading their links and remotes. */
export const hostedOf = (infos: ReadonlyArray<ProductInfo>): KnownHosts =>
  new Map(infos.flatMap((info) => (info.hosted === null ? [] : [[new URL(info.hosted.webUrl).hostname, info.product] as const])))
