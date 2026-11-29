import { describe, expect, it } from 'vitest'

import { ShipFar, ShipStop } from '../src/foundations/vocabulary'
import {
  type ShipAbout,
  type ShipRoute,
  sameRoute,
  shipButtonText,
  takes,
  toggled,
} from '../src/outputs/ShipButton/ShipButton'

/*
 * What a Ship's route says and does at each of its six shapes: whether its
 * review comes first, and whether it pushes, marks ready or merges.
 */

const ABOUT: ShipAbout = { commits: '2 commits', to: 'PR #820', reviewer: 'Sol', theirs: false }
const route = (review: boolean, far: ShipFar): ShipRoute => ({ review, far })
const ROUTES = [
  route(true, ShipFar.Push),
  route(true, ShipFar.Ready),
  route(true, ShipFar.Merge),
  route(false, ShipFar.Push),
  route(false, ShipFar.Ready),
  route(false, ShipFar.Merge),
]

describe('a Ship’s route', () => {
  it('names each of its six shapes', () => {
    expect(ROUTES.map((one) => shipButtonText.routeName(one))).toEqual([
      'Review and push',
      'Review and mark ready',
      'Review and merge',
      'Push now',
      'Push and mark ready',
      'Push and merge',
    ])
    expect(ROUTES.map((one) => shipButtonText.shipAs(one, ABOUT))).toEqual([
      'Review, then push',
      'Review, then mark ready',
      'Review, then merge',
      'Push 2 commits',
      'Push and mark ready',
      'Push and merge',
    ])
  })

  it('says what it will do, whether its review comes first and how far it goes', () => {
    expect(shipButtonText.says(route(true, ShipFar.Push), ABOUT, false)).toBe(
      'Ship reviews the 2 commits, then pushes them to PR #820.',
    )
    expect(shipButtonText.says(route(true, ShipFar.Merge), ABOUT, false)).toBe(
      'Ship reviews the 2 commits, pushes them to PR #820, marks it ready for review, then merges it once the checks main requires pass.',
    )
    expect(shipButtonText.says(route(false, ShipFar.Ready), ABOUT, false)).toBe(
      'Ship pushes the 2 commits to PR #820, then marks it ready for review.',
    )
    expect(shipButtonText.says(route(false, ShipFar.Merge), ABOUT, true)).toBe(
      'Ship pushes the 2 commits to PR #820, then merges it once the checks main requires pass.',
    )
    expect(shipButtonText.says(route(false, ShipFar.Push), ABOUT, false)).toBe('Ship pushes the 2 commits to PR #820.')
  })

  it('says what each stop does on this route, and what it leaves for the person', () => {
    const guide = (stop: ShipStop, one: ShipRoute, about = ABOUT, readyAlready = false) =>
      shipButtonText.guide(stop, one, about, readyAlready)
    expect(guide(ShipStop.Review, route(true, ShipFar.Merge))).toBe(
      'Sol reads your 2 commits. If it finds something, the lead fixes it and it reads again.',
    )
    expect(guide(ShipStop.Review, route(false, ShipFar.Merge))).toBe('Off for this Ship: the commits go up as they are.')
    expect(guide(ShipStop.Push, route(true, ShipFar.Merge))).toBe(
      'Once the review passes, the commits go up to PR #820. Nothing goes up before.',
    )
    expect(guide(ShipStop.Push, route(false, ShipFar.Merge))).toBe('The commits go up to PR #820 straight away.')
    expect(guide(ShipStop.Ready, route(false, ShipFar.Ready), ABOUT, true)).toBe('The pull request is ready for review already.')
    expect(guide(ShipStop.Ready, route(false, ShipFar.Push))).toBe(
      'Off for this Ship: the pull request stays a draft, for you to mark ready later.',
    )
    expect(guide(ShipStop.Ready, route(false, ShipFar.Ready))).toBe(
      'The pull request is marked ready, so people can review it and every check runs.',
    )
    expect(guide(ShipStop.Merge, route(false, ShipFar.Merge), { ...ABOUT, theirs: true })).toBe(
      'Merged into main once someone else approves it and the checks main requires pass.',
    )
    expect(guide(ShipStop.Merge, route(false, ShipFar.Merge))).toBe('Merged into main as soon as the checks main requires pass.')
    expect(guide(ShipStop.Merge, route(false, ShipFar.Ready), { ...ABOUT, theirs: true })).toBe(
      'Off here: main needs someone else’s approval, so merging is up to them.',
    )
    expect(guide(ShipStop.Merge, route(false, ShipFar.Ready))).toBe(
      'Off for this Ship: merging stays yours, one press when you’re ready.',
    )
    expect(shipButtonText.guideNoReviewer(ABOUT)).toBe('This task has no reviewer, so the 2 commits go up as they are.')
  })

  it('says what each far stop does, and names the reviewer or its absence', () => {
    expect(shipButtonText.farNote(ShipFar.Push, ABOUT)).toBe('Pushed to PR #820, still a draft.')
    expect(shipButtonText.farNote(ShipFar.Ready, { ...ABOUT, theirs: true })).toBe(
      'Marked ready for review: someone else merges it.',
    )
    expect(shipButtonText.farNote(ShipFar.Ready, ABOUT)).toBe('Marked ready for review.')
    expect(shipButtonText.farNote(ShipFar.Merge, ABOUT)).toBe('Merged once the checks main requires pass.')
    expect(shipButtonText.reviewOn(ABOUT)).toBe('Sol reads the 2 commits first')
    expect(shipButtonText.reviewOn({ ...ABOUT, reviewer: null })).toBe('Its reviewer reads the 2 commits first')
    expect(shipButtonText.reviewOff(ABOUT)).toBe('The 2 commits go up as they are')
  })

  it('turns each stop on and off, keeping Push always, and knows two routes apart', () => {
    for (const one of ROUTES) {
      expect(takes(one, ShipStop.Review)).toBe(one.review)
      expect(takes(one, ShipStop.Push)).toBe(true)
      expect(takes(one, ShipStop.Ready)).toBe(one.far !== ShipFar.Push)
      expect(takes(one, ShipStop.Merge)).toBe(one.far === ShipFar.Merge)
    }
    expect(takes(route(false, ShipFar.Push), ShipStop.Ready, true)).toBe(true)

    expect(toggled(route(false, ShipFar.Merge), ShipStop.Review, true)).toEqual(route(true, ShipFar.Merge))
    expect(toggled(route(true, ShipFar.Merge), ShipStop.Review, false)).toEqual(route(false, ShipFar.Merge))
    const kept = route(true, ShipFar.Merge)
    expect(toggled(kept, ShipStop.Push, false)).toBe(kept)
    expect(toggled(route(true, ShipFar.Merge), ShipStop.Ready, false)).toEqual(route(true, ShipFar.Push))
    expect(toggled(route(true, ShipFar.Push), ShipStop.Ready, true)).toEqual(route(true, ShipFar.Ready))
    expect(toggled(route(true, ShipFar.Ready), ShipStop.Merge, true)).toEqual(route(true, ShipFar.Merge))
    expect(toggled(route(true, ShipFar.Merge), ShipStop.Merge, false)).toEqual(route(true, ShipFar.Ready))

    expect(sameRoute(route(true, ShipFar.Merge), route(true, ShipFar.Merge))).toBe(true)
    expect(sameRoute(route(true, ShipFar.Merge), route(false, ShipFar.Merge))).toBe(false)
    expect(sameRoute(route(true, ShipFar.Merge), route(true, ShipFar.Ready))).toBe(false)
  })
})
