import { type ReactNode } from 'react'

import type { AccessLine, AccessReason, ConnectionCheck, ConnectPlace, Product, Service } from '@althar/contracts'
import { inOrder } from '@althar/ui/lib'
import { CanState } from '@althar/ui/foundations'
import { Button, CopyButton, LinkButton, Skeleton } from '@althar/ui/primitives'
import {
  ConnectActions,
  type ConnectCan,
  ConnectCard,
  ConnectChecks,
  ConnectClip,
  ConnectCode,
  ConnectFacts,
  ConnectField,
  ConnectFound,
  ConnectPerms,
  ConnectSteps,
  ConnectText,
  ConnectWaiting,
  type ConnectWayOption,
  ConnectWays,
} from '@althar/ui/setup'
import { words } from '@althar/words'

import { useWorkspaceName } from '../../shared/words/workspaceName'
import s from './Connections.module.css'
import type { ConnectModel } from './useConnect'
import { hostOf, hostsCode, ownerOf, placesAt, serviceBrand, serviceName, type StepKind, type Way } from './ways'

/*
 * The walk in to a service, drawn with the kit's card: the ways in first,
 * then each step of the way chosen, then what the connection can do. Every
 * word here is the walk's; what the service said comes in its own words.
 * It is hosted by Settings, in its panel narrowed to a card, and beside a
 * project's or a task's work (ConnectPanel, ConnectDialog).
 */

/** The repositories of some places by their paths; on GitHub, whose token is made for one owner, by name where they share it. */
const repositoriesIn = (places: ReadonlyArray<ConnectPlace>): ReadonlyArray<string> => {
  const paths = [...new Set(places.flatMap((place) => place.repositories))]
  const github = places.every((place) => place.product === 'github')
  return !github || ownerOf(places) === undefined ? paths : paths.map((path) => path.split('/').slice(1).join('/'))
}

/** Repositories to pick on the service's page, past two: one to a line. */
const Names = ({ paths }: { paths: ReadonlyArray<string> }) =>
  paths.length <= 2 ? null : (
    <ul className={s.names}>
      {paths.map((path) => (
        <li key={path}>{path}</li>
      ))}
    </ul>
  )

/** A step that picks repositories: its words, and past two, the list under them. */
const toPick = (paths: ReadonlyArray<string>, line: string): ReactNode => (
  <>
    {line}
    <Names paths={paths} />
  </>
)

const projectsIn = (places: ReadonlyArray<ConnectPlace>) => [...new Set(places.map((place) => place.project))]

const longDate = (iso: string) => new Date(iso).toLocaleDateString(words.tag, { day: 'numeric', month: 'long', year: 'numeric' })

const minutesLeft = (iso: string | null, now = Date.now()) =>
  iso === null ? null : Math.max(0, Math.round((new Date(iso).getTime() - now) / 60_000))

export const text = words.app.connections.connectFlow

/** The line under the card's heading on the ways in: what it is for. */
const forLine = (service: Service, places: ReadonlyArray<ConnectPlace>): string => {
  if (places.length === 0) return hostsCode(service) ? text.hostsFor : text.trackersFor
  const projects = projectsIn(places)
  const instances = [...new Set(places.map((place) => place.webUrl))]
  const paths = [...new Set(places.flatMap((place) => place.repositories))]
  if (paths.length > 2) return text.forMany(projects, paths.length)
  const [only] = instances
  const server = instances.length === 1 && only !== undefined && !/^https:\/\/(github\.com|gitlab\.com|bitbucket\.org)$/.test(only)
  return text.forRepositories(projects, paths, server && only !== undefined ? hostOf(only) : null)
}

/** A way in, as the card offers it. */
/** One way in, as its option says it; `where` is the computer the window's workspace is on, where a sign-in is kept. */
const wayOption = (way: Way, model: ConnectModel, where: string): ConnectWayOption => {
  const service = serviceName(model.service)
  const places = model.guide?.places ?? []
  const host = way.webUrl === null ? '' : hostOf(way.webUrl)
  switch (way.kind) {
    case 'browser': {
      const owner = ownerOf(placesAt(places, way.product, way.webUrl ?? ''))
      const line =
        way.product === 'github'
          ? owner === undefined
            ? text.approve
            : text.approveThenLet(owner)
          : way.product === 'gitlab'
            ? text.inYourBrowser(host)
            : text.approve
      return { id: way.id, title: text.continueWith(service), line, brand: serviceBrand(model.service) }
    }
    case 'cli': {
      const line = way.webUrl === 'https://github.com' ? text.cliHere(way.cli.account, where) : text.cliAt(host, way.cli.account)
      return { id: way.id, title: text.useCli(way.cli.tool), line, icon: 'terminal' }
    }
    case 'token':
      return { id: way.id, ...tokenWords(way, model), icon: 'lock' }
    case 'key':
      return { id: way.id, title: text.trelloKey, line: text.trelloLine, icon: 'lock' }
    case 'server':
      return { id: way.id, title: host, line: text.serverLine(way.place?.project ?? host), icon: 'globe' }
    case 'site':
      return { id: way.id, title: text.site, line: text.siteLine, icon: 'globe' }
  }
}

/**
 * A token way's words, by its product. Signing a connection in again, a
 * token is listed only beside gh's or glab's sign-in, so for GitHub or
 * GitLab; the ways in a walk in are each hosted service's token.
 */
const tokenWords = (way: Way, model: ConnectModel): { readonly title: string; readonly line: string } => {
  const host = hostOf(way.webUrl ?? '')
  if (model.again !== null) return { title: text.newToken, line: text.madeOn(host) }
  switch (way.product) {
    case 'bitbucket_cloud':
      return { title: text.atlassianToken, line: text.atlassianLine }
    case 'linear':
      return { title: text.linearKey, line: text.linearLine }
    case 'clickup':
      return { title: text.clickupToken, line: text.clickupLine }
    default:
      return { title: text.makeToken, line: text.tokenPage(way.product === 'github' ? 'GitHub' : host) }
  }
}

/** A step's heading. */
const stepTitle = (model: ConnectModel, step: StepKind, way: Way): string => {
  const service = serviceName(model.service)
  const product = model.instance?.product ?? way.product
  const host = hostOf(model.instance?.webUrl ?? way.webUrl ?? '')
  const places = model.guide?.places ?? []
  switch (step) {
    case 'code':
      return text.typeCode(service)
    case 'install':
      return text.letIn(ownerOf(placesAt(places, product, way.webUrl ?? '')) ?? service)
    case 'approve':
      return text.approveOn(service)
    case 'cli':
      return text.useCli(way.kind === 'cli' ? way.cli.tool : 'gh')
    case 'server':
      return way.place === undefined ? text.ownService(service) : text.projectsService(way.place.project, service)
    case 'site':
      return text.siteTitle
    case 'key':
      return text.trelloKeyTitle
    case 'make':
      switch (product) {
        case 'bitbucket_cloud':
          return text.makeAtlassian
        case 'jira_cloud':
          return model.again === null ? text.makeAtlassian : text.makeNewAtlassian
        case 'linear':
          return text.makeLinear
        case 'clickup':
          return text.makeClickUp
        case 'github':
          return text.makeOn(host === 'github.com' ? 'GitHub' : host)
        default:
          return text.makeOn(host)
      }
    case 'allow':
      return text.allowTitle
    case 'paste':
      return product === 'linear'
        ? text.pasteKey
        : product === 'trello'
          ? text.pasteTrello
          : model.again === null
            ? text.pasteToken
            : text.pasteNewToken
    case 'check':
      return checkTitle(model, product)
  }
}

const NEEDS: Readonly<Record<Product, ReadonlyArray<AccessLine['need']>>> = {
  github: ['account', 'reach', 'push', 'changes', 'checks', 'issues'],
  gitlab: ['server', 'account', 'reach', 'push', 'changes', 'checks', 'issues'],
  bitbucket_cloud: ['account', 'reach', 'push', 'changes', 'checks'],
  bitbucket_dc: ['server', 'account', 'reach', 'push', 'changes'],
  linear: ['account', 'read', 'comment', 'move'],
  jira_cloud: ['site', 'account', 'read', 'comment', 'move'],
  jira_dc: ['site', 'account', 'read', 'comment', 'move'],
  trello: ['key', 'account', 'read', 'comment', 'move'],
  clickup: ['account', 'read', 'comment', 'move'],
}

/** The lines a product's check has, in its order, before the service has said anything: no server on a hosted service, no reach where no repositories are known. */
const needsOf = (product: Product, hosted: boolean, reaches: boolean): ReadonlyArray<AccessLine['need']> =>
  NEEDS[product].filter((need) => (need !== 'server' || !hosted) && (need !== 'reach' || reaches))

/** A line of the check, as the walk says it. */
const lineText = (need: AccessLine['need'], product: Product, model: ConnectModel, repositories: ReadonlyArray<string>): string => {
  const service = serviceName(model.service)
  switch (need) {
    case 'server':
      return text.needs.server
    case 'site':
      return text.needs.site
    case 'key':
      return text.needs.key
    case 'account':
      return text.needs.account(product, service, !(model.instance !== null && !isHosted(model.instance.webUrl)))
    case 'reach':
      return repositories.length === 0 ? text.needs.reachAll : text.needs.reach(repositories)
    case 'push':
      return text.needs.push
    case 'changes':
      return text.needs.changes(product)
    case 'checks':
      return text.needs.checks(product)
    case 'issues':
      return text.needs.issues
    case 'read':
      return text.needs.read(product)
    case 'comment':
      return text.needs.comment(product)
    case 'move':
      return text.needs.move(product)
  }
}

const isHosted = (webUrl: string) => /^https:\/\/(github\.com|gitlab\.com|bitbucket\.org|linear\.app|trello\.com)$/.test(webUrl)

/** Why a line isn't ok, in the walk's words. */
const whyOf = (reason: AccessReason, line: AccessLine, product: Product, service: string): string => {
  switch (reason.kind) {
    case 'refused':
      return text.why.refused(service)
    case 'scope':
      return text.why.scope(reason.scope)
    case 'permission':
      return text.why.permission(reason.permission)
    case 'role':
      return reason.names !== undefined && reason.names.length > 0 ? text.why.readOnly(reason.names) : text.why.role(reason.role)
    case 'unseen':
      return text.why.unseen(reason.names)
    case 'no_push':
      return text.why.noPush(reason.names)
    case 'not_installed':
      return text.why.notInstalled(reason.owner)
    case 'restricted':
      return text.why.restricted(reason.owner)
    case 'sso':
      return text.why.sso(reason.owner)
    case 'no_check_runs':
      return text.why.noCheckRuns
    case 'unreadable':
      return text.why.unreadable(service)
    case 'failed':
      return reason.message
  }
}

const stateOf = (state: AccessLine['state']): CanState => {
  switch (state) {
    case 'ok':
      return CanState.Can
    case 'no':
      return CanState.Cannot
    case 'unknown':
      return CanState.Unknown
  }
}

/** The levels Bitbucket says a reach at, as its API does: a fact of their own, beside the repositories. */
const LEVELS = ['read', 'write', 'admin']
const isLevel = (fact: string): fact is keyof typeof text.levels => LEVELS.includes(fact)

/** What was found, at a line's end, as the walk says it. */
const factOf = (line: AccessLine, product: Product): string | undefined => {
  if (line.count !== null) return text.counted(product, line.count)
  if (line.fact === null) return undefined
  // Bitbucket's levels are lower case, as its API says them.
  return line.need === 'reach' && isLevel(line.fact) ? text.levels[line.fact] : line.fact
}

/** The check's lines, as they stand: being asked, as the service said, or stopped at a token it didn't take. */
const checkLines = (model: ConnectModel, product: Product): ReadonlyArray<ConnectCan> => {
  const service = serviceName(model.service)
  const webUrl = model.instance?.webUrl ?? ''
  const places = placesAt(model.guide?.places ?? [], product, webUrl)
  const repositories = repositoriesIn(places)
  // What the check reaches, by owner and name where there are two at most, so the owner isn't a fact beside it.
  const whole = [...new Set(places.flatMap((place) => place.repositories))]
  const said = (need: AccessLine['need']) => lineText(need, product, model, need === 'reach' && whole.length <= 2 ? whole : repositories)
  if (model.check !== null) {
    // A reason already said on a line above isn't said again under the next.
    const told = new Set<string>()
    return model.check.lines.map((line) => {
      const fact =
        line.need === 'reach' && whole.length <= 2 && line.count === null && !LEVELS.includes(line.fact ?? '')
          ? undefined
          : factOf(line, product)
      const why = line.reason === null || line.state === 'ok' ? undefined : whyOf(line.reason, line, product, service)
      const fresh = why !== undefined && !told.has(why)
      if (why !== undefined) told.add(why)
      return {
        id: line.need,
        text: said(line.need),
        state: stateOf(line.state),
        ...(fact === undefined || line.state === 'no' ? {} : { fact }),
        ...(fresh ? { why } : {}),
      }
    })
  }
  // Trello's key goes only with a token made for it: Althar's app signs in without one.
  const needs = needsOf(product, isHosted(webUrl), places.length > 0).filter((need) => need !== 'key' || model.way?.kind !== 'browser')
  // Known before the service is asked: the server answered, the site, the key typed.
  const known = (need: AccessLine['need']): string | undefined =>
    need === 'server' || need === 'site' ? hostOf(webUrl) : need === 'key' ? `····${model.key.value.trim().slice(-4)}` : undefined
  return needs.map((need) => {
    const fact = known(need)
    if (fact !== undefined) return { id: need, text: said(need), state: CanState.Can, fact }
    if (model.refused !== null)
      return need === 'account'
        ? { id: need, text: said(need), state: CanState.Cannot, why: text.why.refused(service) }
        : { id: need, text: said(need), state: CanState.Waiting }
    if (need === 'account' && model.connection !== null && model.connection.login !== '')
      return { id: need, text: said(need), state: CanState.Can, fact: model.connection.login }
    return { id: need, text: said(need), state: model.checkError === null ? CanState.Checking : CanState.Waiting }
  })
}

/** The first line the connection can't do, if any. */
const firstNo = (model: ConnectModel) => model.check?.lines.find((line) => line.state === 'no')

const checkTitle = (model: ConnectModel, product: Product): string => {
  const service = serviceName(model.service)
  if (model.refused !== null) return model.again === null ? text.didntTake(service) : text.didntWork
  if (model.checkError !== null) return text.didntAnswer(service)
  if (model.check === null) return text.checking
  const no = firstNo(model)
  if (no === undefined) {
    if (model.again !== null && model.service === 'jira') return text.isBack(service)
    const account = model.check.lines.find((line) => line.need === 'account')?.fact ?? model.connection?.login ?? ''
    // Linear's account is the person and the workspace: who you · Northwind.
    if (product === 'linear' && account.includes(' · ')) return text.connectedTo(account.slice(account.lastIndexOf(' · ') + 3))
    return text.connectedAs(account)
  }
  const reason = no.reason
  switch (no.need) {
    case 'account':
      return model.again === null ? text.didntTake(service) : text.didntWork
    case 'server':
    case 'site':
    case 'key':
      return text.didntAnswer(service)
    case 'reach':
      return reason?.kind === 'restricted'
        ? text.restrictedTitle(reason.owner)
        : reason?.kind === 'sso'
          ? text.ssoTitle(reason.owner)
          : text.cantSee
    case 'push':
      return reason?.kind === 'role'
        ? reason.names !== undefined && reason.names.length > 0
          ? text.cantPushTo(reason.names)
          : text.roleCantPush
        : text.cantPush
    case 'changes':
      return text.cantOpen(product)
    case 'checks':
      return reason?.kind === 'no_check_runs' ? text.cantReadRuns : text.cantReadChecks
    case 'issues':
    case 'read':
      return text.cantReadIssues
    case 'comment':
    case 'move':
      return reason?.kind === 'role' ? text.roleCantChange : text.cantChangeIssues
  }
}

export interface ConnectFlowProps {
  model: ConnectModel
  /** Narrow, as beside a project's work: the code smaller. */
  compact?: boolean
  /** Centred, as a sign-in on its own; or from the left edge of the card or page it is set in. */
  align?: 'centre' | 'start'
}

/** The walk in to a service, as a sign-in card. */
export function ConnectFlow({ model, compact = false, align = 'centre' }: ConnectFlowProps) {
  // Where what connects it is kept: this computer, or the workspace the window is on.
  const { name: where } = useWorkspaceName()
  const service = serviceName(model.service)
  const brand = serviceBrand(model.service)
  const places = model.guide?.places ?? []
  const many = model.ways.length > 1

  if (model.reading)
    return (
      <ConnectCard brand={brand} title={model.again === null ? text.connect(service) : text.again(service)} align={align}>
        <output className={s.reading} aria-label={text.reading}>
          <Skeleton shape="sheet" height={54} />
          <Skeleton shape="sheet" height={54} />
        </output>
      </ConnectCard>
    )

  if (model.way === null || model.step === null) {
    return (
      <ConnectCard brand={brand} title={text.connect(service)} line={forLine(model.service, places)} foot={text.kept(where)} align={align}>
        <ConnectWays label={text.ways(service)} ways={model.ways.map((way) => wayOption(way, model, where))} onChoose={model.choose} />
        {model.serverWay !== null && (
          <ConnectActions align="start">
            <LinkButton onClick={model.chooseServer}>{text.ownServer}</LinkButton>
          </ConnectActions>
        )}
      </ConnectCard>
    )
  }

  const way = model.way
  const step = model.step
  const first = model.at === 0
  const line =
    model.again !== null && first ? text.stopped : !many && first && model.again === null ? wayOption(way, model, where).line : undefined
  const done = step === 'check' && model.check !== null && firstNo(model) === undefined && model.refused === null
  return (
    <ConnectCard
      brand={brand}
      align={align}
      title={stepTitle(model, step, way)}
      // Where the walk is, while it is under way; the check's answer is where it ends, with nothing left to count.
      {...(step === 'check' ? {} : { pager: { steps: way.steps.length, at: model.at } })}
      done={done}
      {...(line === undefined ? {} : { line })}
    >
      <StepBody model={model} step={step} way={way} compact={compact} many={many} />
      {/* One way in, which went straight to its first step: a company's own server stays a press away. */}
      {!many && first && model.again === null && model.serverWay !== null && way.kind !== 'server' && (
        <ConnectActions align="start">
          <LinkButton onClick={model.chooseServer}>{text.ownServer}</LinkButton>
        </ConnectActions>
      )}
    </ConnectCard>
  )
}

/** What a step asks. */
function StepBody({ model, step, way, compact, many }: { model: ConnectModel; step: StepKind; way: Way; compact: boolean; many: boolean }) {
  const service = serviceName(model.service)
  const places = model.guide?.places ?? []
  const product = model.instance?.product ?? way.product
  const webUrl = model.instance?.webUrl ?? way.webUrl ?? ''
  const host = hostOf(webUrl)
  const here = placesAt(places, product, webUrl)
  const owner = ownerOf(here)
  const another = many ? <LinkButton onClick={model.anotherWay}>{text.anotherWay}</LinkButton> : null
  const waitingForToken = (option: boolean) =>
    option ? (
      <ConnectActions>
        <ConnectWaiting>{text.waitingClipboard}</ConnectWaiting>
        <LinkButton onClick={model.pasteMyself}>{text.pasteMyself}</LinkButton>
      </ConnectActions>
    ) : (
      <ConnectActions>
        <LinkButton onClick={model.pasteMyself}>{text.pasteIt}</LinkButton>
      </ConnectActions>
    )
  // The clipboard is watched only for a service whose tokens have a mark of their own.
  const watched = (model.option?.tokenPrefixes.length ?? 0) > 0
  const page = model.instance?.tokenPage ?? null
  const openPage = (label: string) =>
    page === null ? null : (
      <ConnectActions primary>
        <Button trailingIcon="external" onClick={() => model.open(page)}>
          {label}
        </Button>
      </ConnectActions>
    )

  switch (step) {
    case 'code': {
      const signIn = model.signIn
      if (signIn?.ended != null) {
        const install = signIn.install
        return (
          <>
            <ConnectFound tone="no">{signIn.ended}</ConnectFound>
            {install !== undefined && (
              <ConnectActions primary>
                <Button trailingIcon="external" onClick={() => model.open(install)}>
                  {text.installIt}
                </Button>
              </ConnectActions>
            )}
            <ConnectActions>
              <Button onClick={model.retrySignIn}>{text.tryAgain}</Button>
              {another}
            </ConnectActions>
          </>
        )
      }
      if (signIn === null || signIn.code === null)
        return (
          <ConnectActions>
            <ConnectWaiting>{text.waitingFor(service)}</ConnectWaiting>
          </ConnectActions>
        )
      return (
        <>
          <ConnectText>{text.codeOpen(signIn.url.replace(/^https?:\/\//, '').replace(/\?.*$/, ''))}</ConnectText>
          <ConnectCode code={signIn.code} compact={compact} />
          <ConnectActions>
            <ConnectWaiting>{text.waitingApprove(minutesLeft(signIn.expiresAt))}</ConnectWaiting>
          </ConnectActions>
          <ConnectActions>
            <LinkButton onClick={() => model.open(signIn.url)}>{text.openAgain}</LinkButton>
            {another}
          </ConnectActions>
        </>
      )
    }
    case 'approve': {
      const signIn = model.signIn
      if (signIn?.ended != null)
        return (
          <>
            <ConnectFound tone="no">{signIn.ended}</ConnectFound>
            <ConnectActions>
              <Button onClick={model.retrySignIn}>{text.tryAgain}</Button>
              {another}
            </ConnectActions>
          </>
        )
      return (
        <>
          <ConnectText>{text.approveOpen(product, host)}</ConnectText>
          <ConnectActions>
            <ConnectWaiting>{text.waitingFor(host)}</ConnectWaiting>
          </ConnectActions>
          <ConnectActions>
            {signIn !== null && <CopyButton value={signIn.url} text={{ copy: text.copyLink }} />}
            {another}
          </ConnectActions>
        </>
      )
    }
    case 'install': {
      const reach = model.check?.lines.find((line) => line.need === 'reach')
      const reason = reach?.reason?.kind === 'not_installed' ? reach.reason : null
      const login = model.connection?.login ?? ''
      const who = reason?.owner ?? owner ?? service
      return (
        <>
          {login !== '' && (
            <ConnectText>{inOrder(text.notInstalled<ReactNode>(<b>{login}</b>, projectsIn(here), <b>{who}</b>))}</ConnectText>
          )}
          {reason?.url != null && (
            <ConnectActions primary>
              <Button trailingIcon="external" onClick={() => model.open(reason.url ?? '')}>
                {text.install(who)}
              </Button>
            </ConnectActions>
          )}
          <ConnectSteps items={text.installSteps(repositoriesIn(here), (line) => toPick(repositoriesIn(here), line))} />
          <ConnectActions>
            <ConnectWaiting>{text.waitingFor(service)}</ConnectWaiting>
          </ConnectActions>
          <ConnectText tone="note">{text.ownersApprove(who)}</ConnectText>
        </>
      )
    }
    case 'cli': {
      if (way.kind !== 'cli') return null
      const cli = way.cli
      return (
        <>
          <ConnectFacts
            rows={[
              { label: text.account, value: text.accountOn(cli.account, hostOf(cli.webUrl)) },
              ...(cli.scopes === null || cli.scopes.length === 0 ? [] : [{ label: text.scopes, value: cli.scopes.join(', '), mono: true }]),
              { label: text.reaches, value: text.reachesAll(cli.account, owner, product === 'github') },
            ]}
          />
          {model.cli.error !== null && <ConnectFound tone="no">{model.cli.error}</ConnectFound>}
          <ConnectActions primary>
            <Button busy={model.cli.busy} onClick={model.takeCli}>
              {text.useIt}
            </Button>
            {another}
          </ConnectActions>
        </>
      )
    }
    case 'server':
    case 'site': {
      const site = step === 'site'
      const answered = model.address.found
      const typedHost = hostOf(answered?.webUrl ?? model.address.typed)
      const place = way.place
      const said =
        answered === null ? null : answered.product !== null ? (
          <ConnectFound>
            {text.answers(ANSWERS_AS[answered.product], hostOf(answered.webUrl))}
            {place !== undefined && place.remote !== null && hostOf(place.webUrl) === hostOf(answered.webUrl)
              ? text.fromRemote(place.project, place.remote)
              : ''}
          </ConnectFound>
        ) : (
          <ConnectFound tone="no">
            {answered.reason === 'invalid'
              ? text.notAnAddress
              : answered.reason === 'unreachable'
                ? text.nothingAt(typedHost)
                : site
                  ? text.notSite(typedHost)
                  : text.notService(typedHost, service)}
          </ConnectFound>
        )
      const hosted = model.ways.find((candidate) => candidate.kind === 'token' || candidate.kind === 'browser')
      return (
        <>
          <ConnectField
            label={site ? text.siteAddress : text.address}
            type="url"
            value={model.address.typed}
            onChange={model.setAddress}
            onSubmit={model.confirmAddress}
            placeholder={site ? text.sitePlaceholder : text.addressPlaceholder}
            focus={model.address.typed === ''}
          />
          {model.address.finding ? (
            <ConnectActions align="start">
              <ConnectWaiting>{text.asking(typedHost)}</ConnectWaiting>
            </ConnectActions>
          ) : (
            said
          )}
          <ConnectActions primary>
            <Button onClick={model.confirmAddress}>{site ? text.continue : text.makeToken}</Button>
            {!site && hosted !== undefined && hosted.webUrl !== null && (
              <LinkButton onClick={() => model.choose(hosted.id)}>{text.instead(hostOf(hosted.webUrl))}</LinkButton>
            )}
          </ConnectActions>
        </>
      )
    }
    case 'key':
      return (
        <>
          {openPage(text.openPowerUps)}
          <ConnectSteps items={text.trelloKeySteps} />
          <ConnectField
            label={text.keyField}
            value={model.key.value}
            onChange={model.setKey}
            onSubmit={model.confirmKey}
            submit={text.continue}
            mono
            placeholder={text.keyPlaceholder}
            {...(model.key.error === null ? {} : { error: model.key.error })}
          />
        </>
      )
    case 'allow': {
      const key = model.key.value.trim()
      const template = model.option?.tokenHelpForKey ?? null
      return (
        <>
          {template !== null && (
            <ConnectActions primary>
              <Button trailingIcon="external" onClick={() => model.open(template.replace('{key}', encodeURIComponent(key)))}>
                {text.openAllow}
              </Button>
            </ConnectActions>
          )}
          <ConnectText tone="note">{text.madeForKey(key.slice(-4))}</ConnectText>
          <ConnectSteps items={text.allowSteps} />
          {waitingForToken(watched)}
        </>
      )
    }
    case 'make':
      return (
        <MakeBody
          product={product}
          host={host}
          owner={owner}
          here={here}
          watched={watched}
          waitingForToken={waitingForToken}
          openPage={openPage}
        />
      )
    case 'paste':
      return <PasteBody model={model} product={product} service={service} />
    case 'check':
      return <CheckBody model={model} product={product} service={service} owner={owner} page={page} />
  }
}

/** A product as it answers at an address: a company's own server, or a Jira site. */
const ANSWERS_AS: Readonly<Record<Product, string>> = {
  github: 'GitHub Enterprise Server',
  gitlab: 'GitLab',
  bitbucket_cloud: 'Bitbucket',
  bitbucket_dc: 'Bitbucket Data Center',
  linear: 'Linear',
  jira_cloud: 'Jira Cloud',
  jira_dc: 'Jira Data Center',
  trello: 'Trello',
  clickup: 'ClickUp',
}

const GITHUB_PERMISSIONS = text.githubPermissions

const BITBUCKET_SCOPES = [
  { name: 'read:user:bitbucket', why: text.bitbucketWhy.who },
  { name: 'read:workspace:bitbucket', why: text.bitbucketWhy.write },
  { name: 'read:repository:bitbucket' },
  { name: 'write:repository:bitbucket', why: text.bitbucketWhy.push },
  { name: 'read:pullrequest:bitbucket' },
  { name: 'write:pullrequest:bitbucket', why: text.bitbucketWhy.pullRequests },
  { name: 'read:pipeline:bitbucket', why: text.bitbucketWhy.pipelines },
]

function MakeBody({
  product,
  host,
  owner,
  here,
  watched,
  waitingForToken,
  openPage,
}: {
  product: Product
  host: string
  owner: string | undefined
  here: ReadonlyArray<ConnectPlace>
  watched: boolean
  waitingForToken: (option: boolean) => ReactNode
  openPage: (label: string) => ReactNode
}) {
  switch (product) {
    case 'github': {
      const hosted = host === 'github.com'
      return (
        <>
          {openPage(text.open(hosted ? 'GitHub' : host))}
          <ConnectText tone="note">{hosted ? text.githubFilled(owner) : text.classicFilled}</ConnectText>
          {hosted && <ConnectPerms rows={GITHUB_PERMISSIONS} fold />}
          <ConnectSteps
            items={
              hosted
                ? text.githubSteps(here.length === 0 ? null : repositoriesIn(here), (line) => toPick(repositoriesIn(here), line))
                : text.classicSteps
            }
          />
          {waitingForToken(watched)}
        </>
      )
    }
    case 'gitlab':
      return (
        <>
          {openPage(text.open(host))}
          <ConnectText tone="note">{text.gitlabFilled}</ConnectText>
          <ConnectSteps items={host === 'gitlab.com' ? text.gitlabSteps : text.gitlabServerSteps(host)} />
          {waitingForToken(watched)}
        </>
      )
    case 'bitbucket_cloud':
      return (
        <>
          {openPage(text.openAtlassian)}
          <ConnectSteps items={text.bitbucketSteps} />
          <ConnectPerms rows={BITBUCKET_SCOPES} text={{ title: text.scopesToTick }} />
          {waitingForToken(watched)}
        </>
      )
    case 'bitbucket_dc':
      return (
        <>
          {openPage(text.openAccessTokens(host))}
          <ConnectSteps items={text.bitbucketServerSteps} />
          {waitingForToken(false)}
        </>
      )
    case 'jira_cloud':
      return (
        <>
          {openPage(text.openAtlassian)}
          <ConnectSteps items={text.jiraSteps} />
          {waitingForToken(watched)}
        </>
      )
    case 'jira_dc':
      return (
        <>
          {openPage(text.open(host))}
          <ConnectSteps items={text.jiraServerSteps} />
          {waitingForToken(false)}
        </>
      )
    case 'linear':
      return (
        <>
          {openPage(text.openLinear)}
          <ConnectSteps items={text.linearSteps} />
          {waitingForToken(watched)}
        </>
      )
    case 'clickup':
      return (
        <>
          {openPage(text.openClickUp)}
          <ConnectSteps items={text.clickupSteps} />
          {waitingForToken(watched)}
        </>
      )
    case 'trello':
      return null
  }
}

function PasteBody({ model, product, service }: { model: ConnectModel; product: Product; service: string }) {
  const { name: where } = useWorkspaceName()
  const clip = model.clip
  const wantsEmail = (product === 'bitbucket_cloud' || product === 'jira_cloud') && model.again === null
  const email = model.guide?.email ?? null
  const prefix = {
    github: 'github_pat_…',
    gitlab: 'glpat-…',
    bitbucket_cloud: 'ATATT…',
    jira_cloud: 'ATATT…',
    linear: 'lin_api_…',
    trello: 'ATTA…',
    clickup: 'pk_…',
  } as const
  const placeholder = product in prefix ? prefix[product as keyof typeof prefix] : undefined
  return (
    <>
      {wantsEmail && (
        <ConnectField
          label={text.email}
          type="email"
          value={model.token.email}
          onChange={model.setEmail}
          onSubmit={model.submitToken}
          {...(email !== null && model.token.email === email.address ? { hint: text.emailFrom(email.project) } : {})}
          {...(model.token.emailError === null ? {} : { error: model.token.emailError })}
        />
      )}
      {clip !== null && (
        <ConnectClip what={text.looksLike(service, product)} shown={shown(clip)} busy={model.token.saving} onUse={model.takeClip} />
      )}
      <ConnectField
        label={clip === null ? text.pasteIt : text.orPaste}
        type="password"
        mono
        value={model.token.value}
        onChange={model.setToken}
        onSubmit={model.submitToken}
        submit={text.check}
        busy={model.token.saving}
        focus={clip === null && !wantsEmail}
        {...(placeholder === undefined ? {} : { placeholder })}
        {...(model.token.error === null ? {} : { error: model.token.error })}
      />
      <ConnectText tone="note">{text.keptToken(where)}</ConnectText>
    </>
  )
}

/** A token, without its middle: github_pat_11ABX····7Qx. */
const shown = (token: string) => (token.length <= 14 ? `${token.slice(0, 4)}····` : `${token.slice(0, 16)}····${token.slice(-3)}`)

function CheckBody({
  model,
  product,
  service,
  owner,
  page,
}: {
  model: ConnectModel
  product: Product
  service: string
  owner: string | undefined
  page: string | null
}) {
  const lines = checkLines(model, product)
  const list = <ConnectChecks label={text.canDo(service)} items={lines} />
  if (model.refused !== null)
    return (
      <>
        {list}
        <ConnectActions>
          {page !== null && (
            <Button trailingIcon="external" onClick={() => model.openAndPaste(page)}>
              {text.fix.makeNew}
            </Button>
          )}
          <LinkButton onClick={model.pasteMyself}>{text.fix.pasteAnother}</LinkButton>
        </ConnectActions>
      </>
    )
  if (model.checkError !== null)
    return (
      <>
        {list}
        <ConnectFound tone="no">{model.checkError}</ConnectFound>
        <ConnectActions>
          <Button onClick={model.checkAgain}>{text.fix.checkAgain}</Button>
          <LinkButton onClick={model.done}>{text.fix.asItIs}</LinkButton>
        </ConnectActions>
      </>
    )
  if (model.check === null)
    return (
      <>
        {list}
        <ConnectText tone="note">{text.asked(service, owner)}</ConnectText>
      </>
    )
  const no = firstNo(model)
  if (no === undefined) {
    const expiry = model.check.renews
      ? text.expires.renews(service)
      : model.way?.kind === 'cli'
        ? text.expires.cli(model.way.cli.tool)
        : model.check.expiresAt !== null
          ? text.expires.on(longDate(model.check.expiresAt))
          : product === 'trello'
            ? text.expires.never
            : null
    return (
      <>
        {list}
        {expiry !== null && <ConnectText tone="note">{expiry}</ConnectText>}
        <ConnectActions primary>
          <Button onClick={model.done}>{text.done}</Button>
        </ConnectActions>
      </>
    )
  }
  return (
    <>
      {list}
      <Fix model={model} check={model.check} line={no} product={product} service={service} page={page} />
    </>
  )
}

/** How to put right the first thing a connection can't do: the words, and the presses. */
function Fix({
  model,
  check,
  line,
  product,
  service,
  page,
}: {
  model: ConnectModel
  check: ConnectionCheck
  line: AccessLine
  product: Product
  service: string
  page: string | null
}) {
  const reason = line.reason
  const settings = check.settings
  const checkAgain = <LinkButton onClick={model.checkAgain}>{text.fix.checkAgain}</LinkButton>
  const asItIs = <LinkButton onClick={model.done}>{text.fix.asItIs}</LinkButton>
  const change = (url: string) => (
    <Button trailingIcon="external" onClick={() => model.open(url)}>
      {text.fix.changeOn(service)}
    </Button>
  )
  const remake =
    page === null ? null : (
      <Button trailingIcon="external" onClick={() => model.openAndPaste(page)}>
        {text.fix.makeNew}
      </Button>
    )
  /** The fix's words, past two repositories the list of them, and its presses. */
  const listed = (note: string | null, paths: ReadonlyArray<string>, ...presses: ReadonlyArray<ReactNode>) => (
    <>
      {note !== null && <ConnectText tone="note">{note}</ConnectText>}
      <Names paths={paths} />
      <ConnectActions>{presses}</ConnectActions>
    </>
  )
  const row = (note: string | null, ...presses: ReadonlyArray<ReactNode>) => listed(note, [], ...presses)
  if (reason === null) return row(null, checkAgain, asItIs)
  switch (reason.kind) {
    case 'refused':
      return row(
        null,
        remake,
        <LinkButton key="paste" onClick={model.pasteMyself}>
          {text.fix.pasteAnother}
        </LinkButton>,
      )
    case 'scope':
      return product === 'github'
        ? row(text.fix.githubScope(reason.scope), change(reason.url ?? settings), checkAgain, asItIs)
        : row(text.fix.remake(service, reason.scope), remake, asItIs)
    case 'permission':
      return row(text.fix.githubSet(reason.permission, line.need === 'checks'), change(reason.url ?? settings), checkAgain, asItIs)
    case 'unseen':
      return product === 'github' && reason.url !== null
        ? listed(text.fix.githubAdd(reason.names), reason.names, change(reason.url), checkAgain, asItIs)
        : row(null, checkAgain, asItIs)
    case 'no_push': {
      const owner = reason.names[0]?.split('/')[0] ?? ''
      // Althar's app: its owners let it write there; a token: given write access on its page, or one made that has it.
      if (reason.url === null) return listed(text.fix.appPush(owner), reason.names, checkAgain, asItIs)
      return listed(
        product === 'github' ? text.fix.githubPush(reason.names, owner) : text.fix.push(service),
        reason.names,
        change(reason.url),
        checkAgain,
        asItIs,
      )
    }
    case 'not_installed':
      return row(null, checkAgain, asItIs)
    case 'restricted': {
      const token = model.ways.find((candidate) => candidate.kind === 'token')
      return row(
        text.fix.restricted(reason.owner),
        token === undefined ? null : (
          <LinkButton key="token" onClick={() => model.choose(token.id)}>
            {text.fix.tokenInstead}
          </LinkButton>
        ),
        checkAgain,
        asItIs,
      )
    }
    case 'sso':
      return row(
        text.fix.sso(reason.owner),
        <Button key="sso" trailingIcon="external" onClick={() => model.open(reason.url)}>
          {text.fix.authorize(reason.owner)}
        </Button>,
        checkAgain,
        asItIs,
      )
    case 'no_check_runs':
      return row(
        text.fix.classic,
        <Button key="classic" trailingIcon="external" onClick={() => model.openAndPaste(reason.url)}>
          {text.fix.classicToken}
        </Button>,
        asItIs,
      )
    case 'role': {
      const names = reason.names ?? []
      if (names.length === 0) return row(text.fix.role, checkAgain, asItIs)
      const [only, ...more] = names
      const web = model.instance?.webUrl
      // One repository on GitHub: its own fork page, a press away.
      const fork =
        product === 'github' && more.length === 0 && only !== undefined && web !== undefined ? (
          <Button key="fork" trailingIcon="external" onClick={() => model.open(`${web}/${only}/fork`)}>
            {text.fix.fork}
          </Button>
        ) : null
      return listed(text.fix.readOnly(names), names, fork, checkAgain, asItIs)
    }
    case 'unreadable':
      return row(null, asItIs)
    case 'failed':
      return row(reason.message, checkAgain, asItIs)
  }
}
