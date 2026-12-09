import type { ConnectionList } from '@althar/contracts'
import { BrandMark } from '@althar/ui/foundations'
import { Button, LinkButton } from '@althar/ui/primitives'
import { ControlLine, EmptyState, SettingGroup, SettingList, SettingRow, TrackerBinding } from '@althar/ui/setup'

import { productBrand, productName } from '../../shared/words/products'
import { type Opening, openingFor } from '../connections/ConnectDialog'
import { serviceOfProduct } from '../connections/ways'
import { text as frontText, trackerIdOf, type Tracker } from '../project/front'
import { ForkOffer, useForkOffer } from '../repositories/ForkOffer'
import { ArtifactsGroup } from './ArtifactsGroup'
import { Repositories } from '../repositories/Repositories'
import { useRepositories } from '../repositories/useRepositories'
import s from './ProjectSettings.module.css'
import { farText, WorkspaceHolds, type Unshown } from '../workspaces/WorkspaceHolds'
import { HEADING } from './sections'
import { type Standing, standingOf } from './standing'
import { useProjectTracker } from './useProjectTracker'

/*
 * What a project's code and issues are: its repositories, where each is and
 * where its work goes, with the code hosts they push to; then the trackers
 * its tasks' issues are on, each by its mark as it is, saying who Althar is
 * there, or in violet that it isn't connected or is signed out, with the
 * button that connects it or signs in again. Above them, where its issues
 * go: one tracker connected, a workspace of Linear's say, and its team, or,
 * unset, where its issues already are (ADR-059). Connections are Althar's,
 * for every project: managing them is in Althar's own settings.
 */

export const text = {
  trackers: 'Trackers',
  connectTracker: 'Connect a tracker',
  /** Beside a tracker already there: connecting another is still valid, and no call to action. */
  connectAnother: 'Connect another',
  /** On a tracker its issues are on, where another is the one drafts go to. */
  draftsElsewhere: 'Its drafts go to the tracker above',
  issuesOnly: 'Only its issues are here; the bound workspace is above',
  none: 'No tracker yet',
  noneLine: 'Connect Linear, Jira, GitHub, Trello or ClickUp in Settings › Code hosts and trackers, and its issues can become tasks here.',
  /** KES issues · Linear; a tracker whose issues share no key by its name alone: Trello cards. */
  issues: (tracker: Tracker) =>
    tracker.key === null ? frontText.issues(tracker) : `${frontText.issues(tracker)} · ${productName(tracker.product)}`,
  standing: {
    connected: (login: string) => `Connected as ${login}`,
    notConnected: 'Not connected',
    signedOut: (login: string) => `Signed out as ${login}`,
  },
  connect: 'Connect',
  signIn: 'Sign in again',
  openOn: (tracker: Tracker) => `Open on ${productName(tracker.product)}`,
  manage: 'Manage connections',
}

/** Where Althar stands there, in a line: who it is, or in violet what can't happen. */
function StandingLine({ standing }: { standing: Standing }) {
  switch (standing.kind) {
    case 'connected':
      return <>{text.standing.connected(standing.login)}</>
    case 'notConnected':
      return <ControlLine tone="yours">{text.standing.notConnected}</ControlLine>
    case 'signedOut':
      return <ControlLine tone="yours">{text.standing.signedOut(standing.login)}</ControlLine>
  }
}

function TrackerRow({
  tracker,
  list,
  onConnect,
  elsewhere,
  byTeam,
}: {
  tracker: Tracker
  list: ConnectionList | null
  /** Another tracker is the one bound: drafts don't go to this one. */
  elsewhere: boolean
  /** The bound one is a team: its drafts go there. Bound to a workspace alone, each draft's team is chosen with it. */
  byTeam: boolean
  onConnect: (opening: Opening) => void
}) {
  const standing = standingOf(list, tracker)
  const url = tracker.url
  // Signed out, the very connection its issues go through signs in again, whoever else is signed in there.
  const opening: Opening =
    standing.kind === 'signedOut'
      ? { service: serviceOfProduct(tracker.product), again: standing.connectionId }
      : openingFor(list, tracker.product, tracker.at)
  return (
    <SettingRow
      title={text.issues(tracker)}
      note={
        <>
          <StandingLine standing={standing} />
          {elsewhere && <> · {byTeam ? text.draftsElsewhere : text.issuesOnly}</>}
        </>
      }
      mark={<BrandMark brand={productBrand(tracker.product)} size={18} />}
    >
      {() => (
        <>
          {standing.kind !== 'connected' && (
            <Button size="small" variant="signal" onClick={() => onConnect(opening)}>
              {standing.kind === 'signedOut' ? text.signIn : text.connect}
            </Button>
          )}
          {/* Signed out, its page is still there to open; the window opens web pages in the person's browser. */}
          {url !== null && standing.kind !== 'notConnected' && (
            <LinkButton onClick={() => void window.open(url, '_blank')}>{text.openOn(tracker)}</LinkButton>
          )}
        </>
      )}
    </SettingRow>
  )
}

/** Where a window on another computer's workspace can't show a part of this section: what isn't shown, and what still holds. */
const unshownText = {
  repositories: { icon: 'branch', title: (home: string) => `This project’s repositories stay on ${home} for now`, line: farText('them') },
  trackers: {
    icon: 'plug',
    title: (home: string) => `This project’s tracker and artifacts stay on ${home} for now`,
    line: `${farText('them')} Its tasks there still use them.`,
  },
} satisfies Record<string, Unshown>

export function CodeSection({
  projectId,
  trackers,
  list,
  onConnect,
  onManage,
}: {
  projectId: string
  /** The trackers it is on: the one it is bound to first, then those its tasks' issues are on. */
  trackers: ReadonlyArray<Tracker>
  /** The code hosts and trackers connected, and those Althar knows. */
  list: ConnectionList | null
  /** Connects a code host or tracker, over the page. */
  onConnect: (opening: Opening) => void
  /** Althar's own settings, at its code hosts and trackers. */
  onManage: () => void
}) {
  const repositories = useRepositories(projectId)
  const offer = useForkOffer(projectId, repositories.repositories)
  const bound = useProjectTracker(projectId, list)
  // Once one is bound, drafts go there alone: the rest are only where its issues are.
  const binding = trackers.some((tracker) => tracker.bound === true)
  return (
    <>
      <ForkOffer offer={offer} />
      <WorkspaceHolds changes={['SetRepository', 'AddRepositories', 'LeaveOutRepository']} unshown={unshownText.repositories}>
        <Repositories model={repositories} connections={list} onConnect={onConnect} />
      </WorkspaceHolds>
      <WorkspaceHolds reads={['GetProjectTracker']} unshown={unshownText.trackers}>
        <SettingGroup
          title={text.trackers}
          headingLevel={HEADING.part}
          action={
            !binding ? (
              <Button size="small" icon="plug" onClick={() => onConnect('all')}>
                {text.connectTracker}
              </Button>
            ) : (
              <LinkButton onClick={() => onConnect('all')}>{text.connectAnother}</LinkButton>
            )
          }
        >
          <SettingList>
            {bound.trackers.length > 0 && (
              <TrackerBinding
                trackers={bound.trackers}
                value={bound.value}
                container={bound.container}
                containers={bound.containers}
                gone={bound.gone}
                onChange={bound.choose}
                onContainer={bound.chooseContainer}
              />
            )}
            {bound.failed !== null && (
              <p role="alert" className={s.quiet}>
                <ControlLine tone="yours">{bound.failed}</ControlLine>
              </p>
            )}
            {trackers.length === 0 ? (
              <EmptyState icon="plug" variant="flush" title={text.none} line={text.noneLine} headingLevel={4} />
            ) : (
              trackers.map((tracker) => (
                <TrackerRow
                  key={trackerIdOf(tracker)}
                  tracker={tracker}
                  list={list}
                  onConnect={onConnect}
                  elsewhere={binding && tracker.bound !== true}
                  byTeam={bound.container !== null}
                />
              ))
            )}
          </SettingList>
        </SettingGroup>
        <p className={s.quiet}>
          <LinkButton onClick={onManage}>{text.manage}</LinkButton>
        </p>
        <ArtifactsGroup projectId={projectId} />
      </WorkspaceHolds>
    </>
  )
}
