import type { CSSProperties } from 'react'

import { type Words, words } from '@althar/words'

import { Brand } from '../../foundations/brands/brands'
import { Icon } from '../../foundations/Icon/Icon'
import { BrandMark } from '../../foundations/Marks/Marks'
import { cx } from '../../lib/dom/cx'
import { LiveDot } from '../../primitives/LiveDot/LiveDot'
import { RoadmapPicture } from '../ComingNext/RoadmapPicture'
import p from '../ComingNext/RoadmapPicture.module.css'
import s from './AccountDoor.module.css'

/*
 * Why sign in: what an Althar account brings, each drawn as it will work, in the app's own marks: this computer
 * reached from a phone, a workspace Althar runs, tasks in sandboxes of their own, and a team on one project. The phone and
 * the team are Coming next's own pictures; the workspace and the sandboxes are drawn here the same way, on its dotted table.
 * Decoration to assistive technology: each tile's words say it.
 */

export type CloudBenefitKey = 'anywhere' | 'workspaces' | 'sandboxes' | 'teams'

export interface CloudBenefit {
  readonly key: CloudBenefitKey
  readonly title: string
  readonly line: string
  /** Here now, as its words say; else coming. */
  readonly now?: string
}

export type CloudBenefitsText = Words['kit']['screens']['cloudBenefits']

export const cloudBenefitsText: CloudBenefitsText = words.kit.screens.cloudBenefits

const offered = words.kit.screens.cloudBenefitsOffered
const drawn = words.kit.screens.cloudBenefitsPictures

/** What an account brings, as the cloud stands: all of it coming, the relay free. */
export const CLOUD_BENEFITS: readonly CloudBenefit[] = [
  { key: 'anywhere', ...offered.anywhere },
  { key: 'workspaces', ...offered.workspaces },
  { key: 'sandboxes', ...offered.sandboxes },
  { key: 'teams', ...offered.teams },
]

export interface CloudBenefitsProps {
  benefits?: readonly CloudBenefit[]
  /** Four across where there is room, or two by two. */
  layout?: 'row' | 'grid'
  className?: string
  text?: Partial<CloudBenefitsText>
}

/** What an account brings, a drawn tile each. */
export function CloudBenefits({ benefits = CLOUD_BENEFITS, layout = 'row', className, text }: CloudBenefitsProps) {
  const t = { ...cloudBenefitsText, ...text }
  return (
    <ul className={cx(s.benefits, layout === 'grid' && s.benefitsGrid, className)} aria-label={t.label}>
      {benefits.map((one) => (
        <li key={one.key} className={s.benefit}>
          <div className={s.benefitPicture}>
            <Picture of={one.key} />
          </div>
          <div className={s.benefitWords}>
            <span className={cx(s.benefitStage, one.now !== undefined && s.benefitNow)}>
              {one.now !== undefined && <Icon name="check" size={11} />}
              {one.now ?? t.soon}
            </span>
            <span className={s.benefitTitle}>{one.title}</span>
            <span className={s.benefitLine}>{one.line}</span>
          </div>
        </li>
      ))}
    </ul>
  )
}

function Picture({ of }: { of: CloudBenefitKey }) {
  switch (of) {
    case 'anywhere':
      return <RoadmapPicture picture="phone" className={s.benefitFrame} />
    case 'teams':
      return <RoadmapPicture picture="team" className={s.benefitFrame} />
    case 'workspaces':
      return <HomeDrawing />
    case 'sandboxes':
      return <SandboxDrawing />
  }
}

const ink = (name: string) => ({ background: `var(--project-${name})` }) as CSSProperties

/** A workspace Althar runs: online, its projects at work while every laptop is shut. */
function HomeDrawing() {
  return (
    <div className={cx(p.frame, s.benefitFrame)} aria-hidden="true">
      <div className={s.drawCard}>
        <div className={s.drawHead}>
          <span className={s.drawMark}>
            <Icon name="home" size={12} />
          </span>
          <b>{drawn.home}</b>
          <span className={s.drawEnd}>
            <LiveDot /> {drawn.online}
          </span>
        </div>
        <ul className={s.drawRows}>
          <li>
            <i className={s.drawProject} style={ink('teal')} />
            {/* oxlint-disable-next-line althar/worded -- a made-up repository’s name */}
            <span className={s.drawName}>api</span>
            <code>{drawn.running(3)}</code>
          </li>
          <li>
            <i className={s.drawProject} style={ink('clay')} />
            {/* oxlint-disable-next-line althar/worded -- a made-up repository’s name */}
            <span className={s.drawName}>web</span>
            <code>{drawn.running(1)}</code>
          </li>
          <li>
            <Icon name="cloud" size={11} />
            <span className={s.drawName}>{drawn.region}</span>
          </li>
        </ul>
      </div>
    </div>
  )
}

/** Tasks running in Althar Cloud, each in a sandbox of its own, while the laptop sleeps. */
function SandboxDrawing() {
  return (
    <div className={cx(p.frame, s.benefitFrame)} aria-hidden="true">
      <div className={s.drawCard}>
        <div className={s.drawHead}>
          <span className={s.drawMark}>
            <Icon name="cloud" size={12} />
          </span>
          <b>{drawn.cloud}</b>
          <span className={s.drawEnd}>
            <Icon name="computer" size={11} /> {drawn.asleep}
          </span>
        </div>
        <ul className={s.drawRows}>
          <li>
            <BrandMark brand={Brand.ClaudeCode} size={11} />
            <span className={s.drawName}>{drawn.refunds}</span>
            <LiveDot />
          </li>
          <li>
            <BrandMark brand={Brand.Codex} size={11} />
            <span className={s.drawName}>{drawn.webhooks}</span>
            <LiveDot />
          </li>
          <li>
            <BrandMark brand={Brand.ClaudeCode} size={11} />
            <span className={s.drawName}>{drawn.checkout}</span>
            <LiveDot />
          </li>
        </ul>
      </div>
    </div>
  )
}
