import { useState } from 'react'

import type { ConnectionList } from '@althar/contracts'
import { BrandMark } from '@althar/ui/foundations'
import { Button, IconButton, Problem } from '@althar/ui/primitives'
import {
  ControlLine,
  SettingGroup,
  SettingInfo,
  SettingItem,
  SettingItems,
  SettingList,
  SettingNote,
  TrackerBinding,
  upstreamOfferText,
} from '@althar/ui/setup'

import { useWorkToward } from '../../shared/repositories/useWorkToward'
import { productBrand, productName } from '../../shared/words/products'
import { type Opening, openingFor } from '../connections/ConnectDialog'
import { serviceOfProduct } from '../connections/ways'
import { farText, HomeHolds, type Unshown } from '../homes/HomeHolds'
import { text as frontText, trackerIdOf, type Tracker } from '../project/front'
import { useForkOffer } from '../repositories/ForkOffer'
import { Repositories } from '../repositories/Repositories'
import { useRepositories } from '../repositories/useRepositories'
import { ArtifactsGroup } from './ArtifactsGroup'
import { HEADING } from './sections'
import { type Standing, standingOf } from './standing'
import { useProjectTracker } from './useProjectTracker'

/*
 * What a project's code and issues are: its repositories, as modules fanning into the code hosts their work goes to,
 * each opening its own page in place of the section's; then the trackers its tasks' issues are on, where its issues go
 * above them (one tracker connected, a workspace of Linear's say, and its team, or, unset, where its issues already are,
 * ADR-059), each by its mark, saying who Althar is there, or in violet that it isn't connected or is signed out, with
 * the button that connects it or signs in again; one quiet line where there are none; then where artifacts are saved.
 * Connections are Althar's, for every project: managing them is in Althar's own settings.
 */

export const text = {
  trackers: 'Trackers',
  trackersNote:
    'Where its issues are. Connected, an issue can become a task, and a task’s issue moves along with it. Connections are Althar’s, for every project.',
  connectTracker: 'Connect a tracker',
  /** Beside trackers already there: connecting another is still valid, and no call to action. */
  connectAnother: 'Connect another',
  none: 'None yet: Linear, Jira, GitHub, Trello or ClickUp',
  /** On the tracker its drafts go to, where its issues are on others too. */
  draftsHere: 'Drafts go here',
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
  manage: 'Connections',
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

function TrackerItem({
  tracker,
  list,
  draftsHere,
  onConnect,
}: {
  tracker: Tracker
  list: ConnectionList | null
  /** Its drafts go here, where its issues are on others too. */
  draftsHere: boolean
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
    <SettingItem
      mark={<BrandMark brand={productBrand(tracker.product)} size={16} />}
      name={text.issues(tracker)}
      detail={<StandingLine standing={standing} />}
      {...(draftsHere ? { aside: text.draftsHere } : {})}
      // Signed out, its page is still there to open; the window opens web pages in the person's browser.
      {...(url !== null && standing.kind !== 'notConnected'
        ? {
            actions: (
              <IconButton icon="external" size="small" label={text.openOn(tracker)} onClick={() => void window.open(url, '_blank')} />
            ),
          }
        : {})}
      {...(standing.kind === 'connected'
        ? {}
        : {
            control: (
              <Button size="small" variant="signal" onClick={() => onConnect(opening)}>
                {standing.kind === 'signedOut' ? text.signIn : text.connect}
              </Button>
            ),
          })}
    />
  )
}

/** The offer, once, to push a fork's tasks' branches to the repository it forks, where its host says the person can now. */
function ForkOfferNote({ offer: { offering, error, answer } }: { offer: ReturnType<typeof useForkOffer> }) {
  const fork = offering?.fork
  if (offering === null || fork == null) return null
  return (
    <>
      <SettingNote
        tone="yours"
        action={
          <>
            <Button variant="quiet" size="small" onClick={() => answer(offering.id, { notNow: true })}>
              {upstreamOfferText.notNow}
            </Button>
            <Button size="small" onClick={() => answer(offering.id, { changeTarget: 'upstream_branch' })}>
              {upstreamOfferText.accept}
            </Button>
          </>
        }
      >
        {upstreamOfferText.what(fork.upstream)} <SettingInfo>{upstreamOfferText.stays}</SettingInfo>
      </SettingNote>
      {error !== null && <Problem size="small">{error}</Problem>}
    </>
  )
}

/** Where a window on another computer's home can't show a part of this section: what isn't shown, and what still holds. */
const unshownText = {
  repositories: { icon: 'branch', title: (home: string) => `This project’s repositories stay on ${home} for now`, line: farText('them') },
  trackers: {
    icon: 'plug',
    title: (home: string) => `This project’s tracker and artifacts stay on ${home} for now`,
    line: `${farText('them')} Its tasks there still use them.`,
  },
} satisfies Record<string, Unshown>

/** The calls a change to its repositories makes. */
const REPOSITORY_CHANGES = ['SetRepository', 'AddRepositories', 'LeaveOutRepository']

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
  const toward = useWorkToward(projectId)
  const bound = useProjectTracker(projectId, list)
  // The repository whose page is open in place of the section's, and the one last closed, whose card has the focus again.
  const [opened, setOpened] = useState<string | null>(null)
  const [closed, setClosed] = useState<string | undefined>(undefined)
  const repository = opened === null ? undefined : repositories.repositories?.find((one) => one.id === opened)
  if (repository !== undefined)
    return (
      <HomeHolds changes={REPOSITORY_CHANGES} unshown={unshownText.repositories}>
        <Repositories
          model={repositories}
          connections={list}
          onConnect={onConnect}
          onOpen={setOpened}
          opened={{
            id: repository.id,
            toward,
            onBack: () => {
              setClosed(repository.id)
              setOpened(null)
            },
          }}
        />
      </HomeHolds>
    )
  return (
    <>
      <ForkOfferNote offer={offer} />
      <HomeHolds changes={REPOSITORY_CHANGES} unshown={unshownText.repositories}>
        <Repositories
          model={repositories}
          connections={list}
          onConnect={onConnect}
          onOpen={setOpened}
          {...(closed === undefined ? {} : { focused: closed })}
        />
      </HomeHolds>
      <HomeHolds reads={['GetProjectTracker']} unshown={unshownText.trackers}>
        <SettingGroup
          title={text.trackers}
          note={text.trackersNote}
          headingLevel={HEADING.part}
          action={
            <>
              {trackers.length > 0 && (
                <Button variant="quiet" size="small" icon="plug" onClick={() => onConnect('all')}>
                  {text.connectAnother}
                </Button>
              )}
              <Button variant="quiet" size="small" onClick={onManage}>
                {text.manage}
              </Button>
            </>
          }
        >
          {bound.trackers.length > 0 && (
            <SettingList>
              <TrackerBinding
                trackers={bound.trackers}
                value={bound.value}
                container={bound.container}
                containers={bound.containers}
                gone={bound.gone}
                onChange={bound.choose}
                onContainer={bound.chooseContainer}
              />
            </SettingList>
          )}
          {bound.failed !== null && <Problem size="small">{bound.failed}</Problem>}
          {trackers.length === 0 ? (
            <SettingNote
              action={
                <Button variant="quiet" size="small" icon="plug" onClick={() => onConnect('all')}>
                  {text.connectTracker}
                </Button>
              }
            >
              {text.none}
            </SettingNote>
          ) : (
            <SettingItems label={text.trackers}>
              {trackers.map((tracker) => (
                <TrackerItem
                  key={trackerIdOf(tracker)}
                  tracker={tracker}
                  list={list}
                  draftsHere={tracker.bound === true && trackers.length > 1}
                  onConnect={onConnect}
                />
              ))}
            </SettingItems>
          )}
        </SettingGroup>
        <ArtifactsGroup projectId={projectId} />
      </HomeHolds>
    </>
  )
}
