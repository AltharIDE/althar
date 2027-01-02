import { readFileSync } from 'node:fs'
import { join } from 'node:path'

import { assert, it } from '@effect/vitest'
import { Effect } from 'effect'

import type { Credential } from '../src/credentials/credential'
import type { CodeHost, Tracker } from '../src/model/model'
import { hostContract, mergeContract, releaseContract, trackerContract } from './contract'
import {
  makeBitbucketCloud,
  makeBitbucketDataCenter,
  makeClickUp,
  makeGitHub,
  makeGitLab,
  makeJiraCloud,
  makeJiraDataCenter,
  makeLinear,
  makeTrello,
} from './held'
import { bitbucketCloudService } from './services/bitbucketCloud'
import { bitbucketDataCenterService } from './services/bitbucketDataCenter'
import { githubService } from './services/github'
import { gitlabService } from './services/gitlab'
import type { Service } from './services/service'
import { clickUpService, jiraService, linearService, trelloService } from './services/trackers'

/*
 * The contracts on every adapter, over a small service of its product
 * (services/). What each is run on is data the Rust reads too
 * (contractSubjects.json): it runs the same contracts on its own adapters,
 * answered as the service here answered.
 */

interface Subject {
  readonly name: string
  /** Its product, as `makers` has it. */
  readonly make: string
  /** How its service is set up. */
  readonly with?: Readonly<Record<string, boolean>>
  readonly contract: 'host' | 'merging' | 'releasing' | 'tracker'
  readonly path?: ReadonlyArray<string>
  readonly ref?: string
  readonly otherCommit?: string
  /** What the subject gives each time it is asked, in order. */
  readonly branch?: ReadonlyArray<string>
  readonly ready?: ReadonlyArray<number>
  readonly tagName?: ReadonlyArray<string>
}

const subjects = JSON.parse(readFileSync(join(import.meta.dirname, 'contractSubjects.json'), 'utf8')) as ReadonlyArray<Subject>

const credential = Effect.succeed<Credential>({ kind: 'key', token: 'made-up-for-a-test' })
const over = ({ fetch, apiUrl, webUrl }: Service) => ({ fetch, apiUrl, webUrl, credential })

type Made = readonly [Service, CodeHost | Tracker]

const made = (service: Service, make: (options: ReturnType<typeof over>) => Made[1]): Made => [service, make(over(service))]

const makers: Readonly<Record<string, (options: Readonly<Record<string, boolean>>) => Made>> = {
  github: (options) => made(githubService(options), makeGitHub),
  gitlab: (options) => made(gitlabService(options), makeGitLab),
  bitbucket_cloud: (options) => made(bitbucketCloudService(options), makeBitbucketCloud),
  bitbucket_dc: () => made(bitbucketDataCenterService(), makeBitbucketDataCenter),
  linear: () => made(linearService(), makeLinear),
  jira_cloud: () => made(jiraService('cloud'), makeJiraCloud),
  jira_dc: () => made(jiraService('dataCenter'), makeJiraDataCenter),
  trello: () => made(trelloService(), makeTrello),
  clickup: () => made(clickUpService(), makeClickUp),
}

/** What a subject gives, one each time it is asked, and what its service does as it is. */
const inTurn = <T extends string | number>(given: ReadonlyArray<T> = [], does?: (of: string) => void) => {
  let next = 0
  return Effect.sync(() => {
    const one = given[next]
    next += 1
    if (one === undefined) throw new Error('The contract asks its subject for one more than contractSubjects.json gives')
    does?.(String(one))
    return one
  })
}

const services: Array<readonly [string, Service]> = []

for (const subject of subjects) {
  const make = makers[subject.make]
  if (make === undefined) throw new Error(`Nothing makes ${subject.make}`)
  const [service, connector] = make(subject.with ?? {})
  services.push([`${subject.name}, ${subject.contract}`, service])
  const { does } = service
  const { name, path = [], ref = '', otherCommit = '' } = subject
  const [host, tracker] = [connector as CodeHost, connector as Tracker]
  const act = (what: string) => (of: string) => Effect.sync(() => does[what]?.(of))
  if (subject.contract === 'host') hostContract({ name, host, path, branch: inTurn(subject.branch) })
  else if (subject.contract === 'merging') mergeContract({ name, host, path, ready: inTurn(subject.ready, does.ready) })
  else if (subject.contract === 'tracker') trackerContract({ name, tracker, ref })
  else
    releaseContract({
      name,
      host,
      path,
      otherCommit,
      tagName: inTurn(subject.tagName),
      startRun: act('startRun'),
      draft: act('draft'),
      failedRun: act('failedRun'),
    })
}

// Last, once every contract has run: an adapter that asks for more than its service holds would be judged on a 404 it never gets.
it('asks the services nothing they have no answer to', () => {
  assert.deepStrictEqual(
    services.flatMap(([name, { missed }]) => missed.map((asked) => `${name}: ${asked}`)),
    [],
  )
})
