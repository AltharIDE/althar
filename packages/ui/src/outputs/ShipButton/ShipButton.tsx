import { type ReactNode, useRef, useState } from 'react'

import { type Words, words } from '@althar/words'

import { Icon } from '../../foundations/Icon/Icon'
import type { IconName } from '../../foundations/Icon/icons'
import { ShipFar, ShipStop, unreachable } from '../../foundations/vocabulary'
import { cx } from '../../lib/dom/cx'
import { Button } from '../../primitives/Button/Button'
import { Dialog } from '../../primitives/Dialog/Dialog'
import { HoverCard } from '../../primitives/HoverCard/HoverCard'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import { Menu, MenuItem, MenuSegments, MenuSeparator, MenuSwitchItem } from '../../primitives/Menu/Menu'
import { SplitButton } from '../../primitives/SplitButton/SplitButton'
import s from './ShipButton.module.css'

/*
 * Ship, naming its route: the button says every stop (review, push, ready,
 * merge), the ones this Ship skips faded, and its chevron sets them. Hovering
 * it says what it will do in a sentence, with How Ship works a click away: a
 * dialog of the stops in plain words, where a click on a stop's icon turns it
 * on or off for this Ship. Under way, the same button greys and keeps its
 * route, the stop it is at in bold, so nothing beside it competes.
 */

/** A Ship's route: whether its review comes first, and how far it goes. */
export interface ShipRoute {
  readonly review: boolean
  readonly far: ShipFar
}

/** What the words name: the commits that go, where they go, who reviews them, and whether merging is someone else's. */
export interface ShipAbout {
  /** "2 commits". */
  readonly commits: string
  /** "PR #820", or "a new pull request". */
  readonly to: string
  /** The reviewer's name, where it has one. */
  readonly reviewer: string | null
  /** Main needs someone else's approval: merging is theirs. */
  readonly theirs: boolean
}

export type ShipButtonText = Words['kit']['outputs']['shipButton']

const ORDER = [ShipStop.Review, ShipStop.Push, ShipStop.Ready, ShipStop.Merge] as const

export const shipButtonText: ShipButtonText = words.kit.outputs.shipButton

/** Whether a route takes a stop: Push always; Ready where it goes that far, or its pull request is ready already. */
export const takes = (route: ShipRoute, stop: ShipStop, readyAlready = false): boolean => {
  switch (stop) {
    case ShipStop.Review:
      return route.review
    case ShipStop.Push:
      return true
    case ShipStop.Ready:
      return readyAlready || route.far !== ShipFar.Push
    case ShipStop.Merge:
      return route.far === ShipFar.Merge
    default:
      return unreachable(stop)
  }
}

/** A stop turned on or off, the route kept whole: Push always goes, and Merge needs Ready. */
export const toggled = (route: ShipRoute, stop: ShipStop, on: boolean): ShipRoute => {
  switch (stop) {
    case ShipStop.Review:
      return { ...route, review: on }
    case ShipStop.Push:
      return route
    case ShipStop.Ready:
      return { ...route, far: on ? ShipFar.Ready : ShipFar.Push }
    case ShipStop.Merge:
      return { ...route, far: on ? ShipFar.Merge : ShipFar.Ready }
    default:
      return unreachable(stop)
  }
}

export const sameRoute = (one: ShipRoute, other: ShipRoute) => one.review === other.review && one.far === other.far

const ICON: Record<ShipStop, IconName> = {
  [ShipStop.Review]: 'search',
  [ShipStop.Push]: 'up',
  [ShipStop.Ready]: 'pr',
  [ShipStop.Merge]: 'after',
}

export interface ShipRouteLineProps {
  route: ShipRoute
  readyAlready?: boolean
  /** Under way: the stop it is at, in bold, the ones before it done and those after faded. */
  at?: ShipStop
  text?: Partial<ShipButtonText>
}

/** The route, small: every stop with arrows between, the ones it skips faded. */
export function ShipRouteLine({ route, readyAlready = false, at, text }: ShipRouteLineProps) {
  const t = { ...shipButtonText, ...text }
  const atIndex = at === undefined ? -1 : ORDER.indexOf(at)
  const taken = ORDER.filter((stop) => takes(route, stop, readyAlready))
  return (
    <small className={s.line} aria-label={t.lineLabel(taken.map((stop) => t.line[stop]))}>
      {ORDER.map((stop, i) => (
        <span
          key={stop}
          className={s.stop}
          aria-hidden="true"
          data-skipped={!takes(route, stop, readyAlready) || undefined}
          data-step={atIndex < 0 ? undefined : i < atIndex ? 'done' : i === atIndex ? 'now' : 'next'}
        >
          {i > 0 && <Icon name="arrow" size={10} className={s.sep} />}
          {t.line[stop]}
        </span>
      ))}
    </small>
  )
}

export interface ShipGuideProps {
  route: ShipRoute
  about: ShipAbout
  readyAlready?: boolean
  /** Whether a review can come first: without a reviewer, its stop can't be turned on, and says why. */
  reviewable?: boolean
  /** Turns a stop on or off for this Ship; without it, the stops are only read. */
  onRoute?: (route: ShipRoute) => void
  /** Ships on the route as it stands: offered once the route has changed here. */
  onShip?: () => void
  onClose: () => void
  /** Where focus goes as it closes, when what opened it is gone: its menu's item. */
  returnFocus?: () => HTMLElement | null
  text?: Partial<ShipButtonText>
}

/** How Ship works: the stops as a path, in plain words for this route; a click on a stop's icon turns it on or off. */
export function ShipGuide({
  route,
  about,
  readyAlready = false,
  reviewable = true,
  onRoute,
  onShip,
  onClose,
  returnFocus,
  text,
}: ShipGuideProps) {
  const t = { ...shipButtonText, ...text }
  // The route it opened on: once it changes here, the dialog ends on the Ship it makes.
  const [opened] = useState(route)
  const changed = !sameRoute(route, opened)
  return (
    <Dialog
      title={t.howItWorks}
      description={onRoute === undefined ? t.intro : `${t.intro} ${t.introEdit}`}
      width={480}
      tall
      onClose={onClose}
      {...(returnFocus === undefined ? {} : { returnFocus })}
      actions={
        changed && onShip !== undefined ? (
          <>
            <Button onClick={onClose}>{t.close}</Button>
            <Button
              variant="signal"
              onClick={() => {
                onShip()
                onClose()
              }}
            >
              {t.shipAs(route, about)}
            </Button>
          </>
        ) : (
          <Button variant="signal" onClick={onClose}>
            {t.gotIt}
          </Button>
        )
      }
    >
      <ol className={s.path}>
        {ORDER.map((stop) => {
          const on = takes(route, stop, readyAlready)
          const noReviewer = stop === ShipStop.Review && !reviewable
          const fixed = stop === ShipStop.Push || (stop === ShipStop.Ready && readyAlready) || noReviewer || onRoute === undefined
          const why = onRoute === undefined ? undefined : stop === ShipStop.Push ? t.pushAlways : noReviewer ? t.noReviewer : undefined
          const name = t.stop[stop]
          return (
            <li key={stop} className={s.step} data-skipped={!on || undefined}>
              {fixed ? (
                <span className={s.mark} {...(why === undefined ? {} : { title: why })}>
                  <Icon name={ICON[stop]} size={14} />
                </span>
              ) : (
                <button
                  type="button"
                  className={cx(s.mark, s.press)}
                  aria-pressed={on}
                  aria-label={on ? t.skip(name) : t.bringBack(name)}
                  title={on ? t.skip(name) : t.bringBack(name)}
                  onClick={() => onRoute?.(toggled(route, stop, !on))}
                >
                  <Icon name={ICON[stop]} size={14} />
                </button>
              )}
              <span className={s.words}>
                <b>
                  {name}
                  {!on && <span className={s.off}>{t.off}</span>}
                </b>
                <span>{noReviewer && !on ? t.guideNoReviewer(about) : t.guide(stop, route, about, readyAlready)}</span>
              </span>
            </li>
          )
        })}
      </ol>
      {changed && onShip !== undefined && <p className={s.foot}>{t.forThisShip}</p>}
    </Dialog>
  )
}

export interface ShipButtonProps {
  /** The route this Ship takes: as chosen for it, else the task's own. */
  route: ShipRoute
  /** Changes the route: before Ship, for this Ship; under way, its route from here. */
  onRoute: (route: ShipRoute) => void
  about: ShipAbout
  /** Whether a review can come first: without a reviewer, Review first stays off. */
  reviewable?: boolean
  /** Its pull request is ready for review already: Ready is no stop to skip. */
  readyAlready?: boolean
  /** The route the person's Ships take unless they choose another; with `onMakeDefault`, the menu offers to make this one it. */
  defaultRoute?: ShipRoute
  onMakeDefault?: () => void
  /** Why it goes less far than their default, at the menu's foot. */
  note?: ReactNode
  /** Ships on the route. Without it, under way. */
  onShip?: () => void
  /** Under way: what it is doing, in Ship's place, and the stop it is at. */
  underWay?: { readonly label: string; readonly at: ShipStop } | null
  /** Under way at its review: stops it, and the commits go up as they are. */
  onSkipReview?: () => void
  /** Under way at its merge stop, waiting on its checks: sunk into the card, nothing to press but its chevron. */
  waiting?: boolean
  disabled?: boolean
  className?: string
  text?: Partial<ShipButtonText>
}

/** Ship, its route on it: the chevron sets the route, a hover says what it does, and How Ship works explains each stop. */
export function ShipButton({
  route,
  onRoute,
  about,
  reviewable = true,
  readyAlready = false,
  defaultRoute,
  onMakeDefault,
  note,
  onShip,
  underWay = null,
  onSkipReview,
  waiting = false,
  disabled = false,
  className,
  text,
}: ShipButtonProps) {
  const t = { ...shipButtonText, ...text }
  const [guide, setGuide] = useState(false)
  const more = useRef<HTMLButtonElement>(null)
  const going = underWay !== null
  const fars = [ShipFar.Push, ShipFar.Ready, ShipFar.Merge].filter(
    // A pull request ready already can't go back to a draft: as far as a push is as far as Ready.
    (far) => !(far === ShipFar.Push && (readyAlready || (going && underWay.at !== ShipStop.Review && underWay.at !== ShipStop.Push))),
  )
  const shownFar = readyAlready && route.far === ShipFar.Push ? ShipFar.Ready : route.far
  const isDefault = defaultRoute === undefined || sameRoute(route, defaultRoute)
  const menu = (
    <>
      {going ? (
        underWay.at === ShipStop.Review &&
        onSkipReview !== undefined && (
          <MenuItem description={t.skipReviewNote(about)} onSelect={onSkipReview}>
            {t.skipReview}
          </MenuItem>
        )
      ) : (
        <MenuSwitchItem
          checked={route.review}
          disabled={!reviewable}
          onCheckedChange={(review) => onRoute({ ...route, review })}
          note={!reviewable ? t.noReviewer : route.review ? t.reviewOn(about) : t.reviewOff(about)}
        >
          {t.reviewFirst}
        </MenuSwitchItem>
      )}
      <MenuSegments
        label={t.goesAsFarAs}
        value={shownFar}
        onChange={(far) => {
          const picked = fars.find((one) => one === far)
          if (picked !== undefined) onRoute({ ...route, far: picked })
        }}
        options={fars.map((far) => ({ value: far, label: t.far[far], description: t.farNote(far, about) }))}
      />
      {defaultRoute !== undefined && onMakeDefault !== undefined && (
        <>
          <MenuSeparator />
          <MenuItem
            disabled={isDefault}
            description={isDefault ? t.isDefault(t.routeName(defaultRoute)) : t.insteadOf(t.routeName(defaultRoute))}
            onSelect={onMakeDefault}
          >
            {t.makeDefault}
          </MenuItem>
        </>
      )}
      <MenuSeparator />
      <MenuItem icon="info" onSelect={() => setGuide(true)}>
        {t.howItWorks}
      </MenuItem>
    </>
  )
  const label = (
    <span className={s.two}>
      <b>{going ? underWay.label : t.ship}</b>{' '}
      <ShipRouteLine route={route} readyAlready={readyAlready} {...(going ? { at: underWay.at } : {})} text={t} />
    </span>
  )
  return (
    <>
      <SplitButton
        variant={going ? 'default' : 'signal'}
        className={cx(s.ship, going && s.going, going && waiting && s.sunk, className)}
        disabled={disabled}
        {...(going ? { 'aria-disabled': true } : {})}
        onClick={going ? undefined : onShip}
        moreLabel={t.more}
        moreRef={more}
        menu={(trigger) => (
          <Menu trigger={trigger} label={t.more} align="end" width={310} {...(note === undefined || going ? {} : { note })}>
            {menu}
          </Menu>
        )}
        {...(going
          ? {}
          : {
              around: (main) => (
                <HoverCard
                  placement="below"
                  align="center"
                  width={300}
                  card={
                    <span className={s.says}>
                      <span>{t.says(route, about, readyAlready)}</span>
                      <LinkButton onClick={() => setGuide(true)}>{t.howItWorks}</LinkButton>
                    </span>
                  }
                >
                  {main}
                </HoverCard>
              ),
            })}
      >
        {label}
      </SplitButton>
      {guide && (
        <ShipGuide
          route={route}
          about={about}
          readyAlready={readyAlready}
          reviewable={reviewable}
          {...(going ? {} : { onRoute, ...(onShip === undefined ? {} : { onShip }) })}
          onClose={() => setGuide(false)}
          returnFocus={() => more.current}
          text={t}
        />
      )}
    </>
  )
}
