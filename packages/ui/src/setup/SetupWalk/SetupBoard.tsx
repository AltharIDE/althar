import type { ReactNode } from 'react'

import { Icon, type IconName } from '../../foundations/Icon/Icon'
import { cx } from '../../lib/dom/cx'
import { Spinner } from '../../primitives/Spinner/Spinner'
import s from './SetupWalk.module.css'

/*
 * A setup walk's drawing, as Connect a workspace and Add a worker open on it: what is already here and what is being set up,
 * joined by a line drawn as the connection between them stands (drafted, being reached, found, connecting, connected,
 * or broken where it failed), the new one's card drawn in pencil until it's found, filling in as it's typed and found.
 * Each part is marked (`data-part`: here, there, wire), so a dialog can carry it through a page's change.
 */

/** How the connection stands, as the line draws it; `intro` and `setup`, a walk's first pages, before there is one. */
export type SetupStage = 'intro' | 'setup' | 'empty' | 'draft' | 'checking' | 'refused' | 'found' | 'connecting' | 'connected'

/** What is already here: its picture, its name and a line under it. */
export interface SetupBoardHere {
  icon: IconName
  name: string
  where?: string | undefined
}

/** What is being set up, as far as it's known. */
export interface SetupBoardThere {
  icon: IconName
  /** Its name, or what stands in for one not given yet (`unnamed`, drawn faint). */
  name: string
  unnamed?: boolean | undefined
  /** Where it is, in mono; none for no line. `nowhere`: what stands in for it, drawn faint. */
  where?: string | undefined
  nowhere?: boolean | undefined
  /** Found: inked in, no longer in pencil. */
  found: boolean
  /** Beside its name: how it stands, once it's connected. */
  aside?: ReactNode
  /** Under its name, always: what it will hold. */
  under?: ReactNode
  /** What finding it shows, unfolding under its name while `revealed`. */
  reveal?: ReactNode
  revealed?: boolean | undefined
}

export interface SetupBoardProps {
  stage: SetupStage
  /** How it's made, over the line: ssh, https. */
  how: string
  here: SetupBoardHere
  there: SetupBoardThere
  className?: string | undefined
}

export function SetupBoard({ stage, how, here, there, className }: SetupBoardProps) {
  return (
    <div className={cx(s.board, className)} data-stage={stage}>
      <div className={s.card} data-part="here">
        <span className={s.glyph}>
          <Icon name={here.icon} size={15} />
        </span>
        <span className={s.words}>
          <span className={s.name} title={here.name}>
            {here.name}
          </span>
          {here.where !== undefined && <span className={s.where}>{here.where}</span>}
        </span>
      </div>
      <Wire stage={stage} how={how} />
      <div className={s.card} data-part="there" data-found={there.found || undefined}>
        <div className={s.head}>
          <span className={s.glyph}>
            <Icon name={there.icon} size={15} />
          </span>
          <span className={s.words}>
            <span className={s.name} data-empty={there.unnamed || undefined} title={there.name}>
              {there.name}
            </span>
            {there.where !== undefined && (
              <span className={s.where} data-empty={there.nowhere || undefined} title={there.where}>
                {there.where}
              </span>
            )}
          </span>
          {there.aside}
        </div>
        {there.under}
        {there.reveal !== undefined && (
          <div className={s.reveal} data-on={there.revealed || undefined}>
            <div className={s.revealInner}>{there.reveal}</div>
          </div>
        )}
      </div>
    </div>
  )
}

/** The line between the two: how the connection stands, with how it's made over it. */
function Wire({ stage, how }: { stage: SetupStage; how: string }) {
  const broken = stage === 'refused'
  return (
    <div className={s.wire} data-part="wire" aria-hidden="true">
      <span className={s.how}>{how}</span>
      <svg className={s.line} viewBox="0 0 100 12" preserveAspectRatio="none">
        {broken ? (
          <>
            <line x1="0" y1="6" x2="40" y2="6" vectorEffect="non-scaling-stroke" />
            <line x1="60" y1="6" x2="100" y2="6" vectorEffect="non-scaling-stroke" />
          </>
        ) : (
          <line x1="0" y1="6" x2="100" y2="6" vectorEffect="non-scaling-stroke" />
        )}
        {(stage === 'connecting' || stage === 'intro') && (
          <line className={s.comet} x1="0" y1="6" x2="100" y2="6" vectorEffect="non-scaling-stroke" />
        )}
      </svg>
      <span className={s.node}>
        {stage === 'checking' && <Spinner size="small" />}
        {broken && <Icon name="close" size={11} />}
        {stage === 'connected' && <Icon name="check" size={12} />}
      </span>
    </div>
  )
}
