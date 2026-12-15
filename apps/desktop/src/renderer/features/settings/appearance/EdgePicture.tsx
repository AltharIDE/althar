import { Logo, ProjectInk } from '@althar/ui/foundations'
import { EdgeSheet, type EdgeWork, Island, NeedLine, type ProjectRef } from '@althar/ui/home'
import { EdgeScene } from '@althar/ui/setup'
import { words } from '@althar/words'

import { kindWords } from '../../../shared/calls/calls'
import type { Need } from '../../home/needs'

/*
 * What Althar would put at the edge of the screen, drawn with the real
 * island and sheet in a slice of the screen: what waits on the person and
 * how much is in progress, as the home has it now. With nothing under way
 * it shows a moment that has some, so there is something to see.
 */

/** A call of the edge's sheet, as the home would give it. */
export type EdgeCall = Pick<Need, 'id' | 'kind' | 'project' | 'title' | 'command' | 'brief'>

/** What waits and how much is in progress now, for the pictures. */
export interface EdgeGlance {
  readonly waiting: number
  /** The first few that wait. */
  readonly needs: ReadonlyArray<EdgeCall>
  readonly work: EdgeWork
}

const KESTREL: ProjectRef = { seed: 'kestrel', ink: ProjectInk.Ochre, name: 'Kestrel' }
const HALYARD: ProjectRef = { seed: 'halyard', ink: ProjectInk.Teal, name: 'Halyard' }

const example = words.app.settings.edgeExample

/** A moment with work in it, for a picture when nothing is under way. */
export const EXAMPLE: EdgeGlance = {
  waiting: 2,
  needs: [
    { id: 'e1', kind: kindWords.permission, project: KESTREL, title: example.publish, command: 'npm publish --access public' },
    { id: 'e2', kind: kindWords.ready, project: HALYARD, title: example.retry, brief: example.brief },
  ],
  work: { inProgress: 3, held: 1 },
}

/** The glance to draw: the home's, or the example where nothing waits or is in progress. */
export const shownGlance = (glance: EdgeGlance | undefined): EdgeGlance =>
  glance === undefined || (glance.needs.length === 0 && glance.work.inProgress === 0) ? EXAMPLE : glance

const sheetOf = (glance: EdgeGlance, tone: 'ink' | 'paper') => (
  <EdgeSheet
    tone={tone}
    waiting={glance.waiting}
    needs={glance.needs.map((need) => (
      <NeedLine
        key={need.id}
        kind={need.kind}
        project={need.project}
        title={need.title}
        {...(need.command === undefined ? {} : { command: need.command })}
        {...(need.brief === undefined ? {} : { brief: need.brief })}
      />
    ))}
    work={glance.work}
  />
)

/** Round the notch: the island open, as pointing at it opens it. Drawn as tall as `height` says, before it is scaled to fit. */
export function IslandPicture({ glance, height }: { glance: EdgeGlance; height?: number }) {
  return (
    <EdgeScene
      notch
      {...(height === undefined ? {} : { height })}
      top={
        <Island notch={{ width: 180, height: 32 }} waiting={glance.waiting} open>
          {sheetOf(glance, 'ink')}
        </Island>
      }
    />
  )
}

/** In the menu bar: the mark with its count, and its sheet open under it. */
export function MenuPicture({ glance, height }: { glance: EdgeGlance; height?: number }) {
  return (
    <EdgeScene
      {...(height === undefined ? {} : { height })}
      menuItem={
        <>
          <Logo size={12} />
          {glance.waiting > 0 ? glance.waiting : null}
        </>
      }
      sheet={sheetOf(glance, 'paper')}
    />
  )
}
