import { type CSSProperties, type ReactNode } from 'react'

import { words } from '@althar/words'

import { inOrder } from '../../lib/dom/inOrder'
import { Brand } from '../../foundations/brands/brands'
import { Icon } from '../../foundations/Icon/Icon'
import { Logo } from '../../foundations/Logo/Logo'
import { BrandMark } from '../../foundations/Marks/Marks'
import { cx } from '../../lib/dom/cx'
import { Button } from '../../primitives/Button/Button'
import { LiveDot } from '../../primitives/LiveDot/LiveDot'
import p from './RoadmapPicture.module.css'

/** The things on the roadmap the kit draws. */
export type RoadmapPictureKey = 'installer' | 'trigger' | 'phone' | 'simulator' | 'knowledge' | 'team'

/** Windows' mark, in the ink around it. */
const WindowsMark = () => (
  <svg viewBox="0 0 24 24" width={11} height={11} aria-hidden="true">
    <path fill="currentColor" d="M3 3h8.5v8.5H3zM12.5 3H21v8.5h-8.5zM3 12.5h8.5V21H3zM12.5 12.5H21V21h-8.5z" />
  </svg>
)

/*
 * Each coming thing, drawn as it will work, in the app's own marks and type:
 * a short loop that shows what changes (the installer's publisher, an event
 * starting a task, an ask answered from a phone, a lead trying the app it
 * changed, a project's notes, a team on one project). Decoration to
 * assistive technology: the card's words say it. With motion reduced, each
 * stands on how it ends.
 */

/** Windows signing: the installer, its publisher unknown, then Althar's, verified. */
function Installer() {
  const t = words.kit.screens.roadmapPicture.installer
  return (
    <div className={p.installer}>
      <div className={p.dialog}>
        <div className={p.dialogBar}>
          <WindowsMark />
          <span>{t.window}</span>
        </div>
        <div className={p.dialogBody}>
          <Logo size={30} />
          <span className={p.dialogWords}>
            <b>{t.title}</b>
            <span>{t.everyone}</span>
          </span>
        </div>
        <div className={p.publisher}>
          <span className={p.pubLabel}>{t.publisher}</span>
          <span className={p.pubStates}>
            <span className={p.unknown}>
              <Icon name="problem" size={12} />
              {t.unknown}
            </span>
            <span className={p.verified}>
              <Icon name="lock" size={12} />
              {t.verified}
            </span>
          </span>
        </div>
        <div className={p.dialogFoot}>
          <Button size="small" variant="quiet" tabIndex={-1}>
            {t.cancel}
          </Button>
          <Button size="small" variant="ink" tabIndex={-1}>
            {t.install}
          </Button>
        </div>
        <span className={p.seal}>
          <Icon name="check" size={14} />
        </span>
      </div>
    </div>
  )
}

/** Event-based automations: main goes red, the automation's rule takes it, a fix starts. */
function Trigger() {
  const t = words.kit.screens.roadmapPicture.trigger
  return (
    <div className={p.trigger}>
      <div className={`${p.node} ${p.event}`}>
        <span className={p.nodeMark}>
          <BrandMark brand={Brand.GitHub} size={14} />
        </span>
        <span className={p.nodeWords}>
          <b>{t.failed}</b>
          {/* oxlint-disable-next-line althar/worded -- a made-up repository and check, by their names */}
          <code>kestrel-api · test</code>
        </span>
      </div>
      <span className={`${p.wire} ${p.wireA}`}>
        <i />
      </span>
      <div className={`${p.node} ${p.rule}`}>
        <span className={`${p.nodeMark} ${p.ruleMark}`}>
          <Icon name="automation" size={14} />
        </span>
        <span className={p.nodeWords}>
          <b>{t.rule}</b>
          <span>{t.when}</span>
        </span>
      </div>
      <span className={`${p.wire} ${p.wireB}`}>
        <i />
      </span>
      <div className={`${p.node} ${p.started}`}>
        <span className={p.nodeMark}>
          <BrandMark brand={Brand.ClaudeCode} size={14} />
        </span>
        <span className={p.nodeWords}>
          <b>{t.task}</b>
          <span className={p.running}>
            <LiveDot pulse />
            {t.running}
          </span>
        </span>
      </div>
    </div>
  )
}

/** The mobile app: a task's ask comes to the phone, and is allowed there. */
function Phone() {
  const t = words.kit.screens.roadmapPicture.phone
  return (
    <div className={p.phoneScene}>
      <div className={p.phone}>
        <div className={p.phoneTop}>
          <span>14:02</span>
          <span className={p.island} />
          <span className={p.bars} />
        </div>
        <div className={p.notice}>
          <div className={p.noticeHead}>
            <span className={p.appIcon}>
              <Logo size={11} />
            </span>
            <span>Althar</span>
            <span className={p.noticeWhen}>{t.now}</span>
          </div>
          <b>{t.asks}</b>
          <span className={p.noticeWhat}>
            {/* oxlint-disable-next-line althar/worded -- a command */}
            {inOrder(t.run(<code>bun test src/refunds</code>))}
          </span>
          <div className={p.noticeWays}>
            <Button size="small" variant="quiet" tabIndex={-1}>
              {t.deny}
            </Button>
            <span className={p.press}>
              <Button size="small" variant="signal" tabIndex={-1}>
                {t.allow}
              </Button>
            </span>
          </div>
        </div>
        <div className={p.allowed}>
          <LiveDot pulse />
          <span>
            <b>{t.allowed}</b> · {t.testsRunning}
          </span>
        </div>
        <span className={p.homeBar} />
      </div>
    </div>
  )
}

/** Integrated simulators: the lead taps through the app it changed, and brings back what it saw. */
function Simulator() {
  const t = words.kit.screens.roadmapPicture.simulator
  return (
    <div className={p.sim}>
      <div className={p.thread}>
        <div className={p.said}>
          <span className={p.saidMark}>
            <BrandMark brand={Brand.ClaudeCode} size={12} />
          </span>
          <span>{t.tried}</span>
        </div>
        <div className={p.shot}>
          <span className={p.shotScreen}>
            <Icon name="check" size={12} />
          </span>
          <span className={p.shotWords}>
            <b>{t.paid}</b>
            <span>{t.screenshot}</span>
          </span>
        </div>
        <div className={p.said2}>{t.result}</div>
      </div>
      <div className={p.device}>
        <span className={p.deviceIsland} />
        <div className={p.screen}>
          <div className={p.cart}>
            <span className={p.cartTitle}>{t.cart}</span>
            <span className={p.cartLine}>
              <i />
              <span>€24.00</span>
            </span>
            <span className={p.cartLine}>
              <i />
              <span>€18.00</span>
            </span>
            <span className={p.cartTotal}>
              <span>{t.total}</span>
              <b>€42.00</b>
            </span>
            <span className={p.pay}>
              {t.pay}
              <span className={p.tap} />
            </span>
          </div>
          <div className={p.paid}>
            <span className={p.paidMark}>
              <Icon name="check" size={16} />
            </span>
            <b>{t.paid}</b>
            <span>€42.00</span>
          </div>
        </div>
      </div>
    </div>
  )
}

const { queue, bun, tokens } = words.kit.screens.roadmapPicture.knowledge
const NOTES = [
  { ...queue, icon: 'pr' },
  { ...bun, icon: 'file' },
  { ...tokens, icon: 'session' },
] as const

/** Its place in a run that comes in one after another. */
const nth = (i: number) => ({ '--i': i }) as CSSProperties

/** The project knowledge store: what the project learned, each with its source, and every agent starting from it. */
function Knowledge() {
  return (
    <div className={p.know}>
      <ul className={p.notes}>
        {NOTES.map((note, i) => (
          <li key={note.what} style={nth(i)}>
            <b>{note.what}</b>
            <span className={p.from}>
              <Icon name={note.icon} size={11} />
              {note.from}
            </span>
          </li>
        ))}
      </ul>
      <div className={p.readers}>
        {[Brand.ClaudeCode, Brand.Codex, Brand.GeminiCli].map((brand, i) => (
          <span key={brand} className={p.reader} style={nth(i)}>
            <BrandMark brand={brand} size={14} />
          </span>
        ))}
      </div>
    </div>
  )
}

const PEOPLE = ['AK', 'MR', 'JS'] as const

/** Teams, in the cloud: a project shared, its people and a hosted agent at work on it. */
function Team() {
  const t = words.kit.screens.roadmapPicture.team
  return (
    <div className={p.team}>
      <div className={p.teamHead}>
        <span className={p.projMark}>m</span>
        {/* oxlint-disable-next-line althar/worded -- a made-up project’s name */}
        <b>kestrel</b>
        <span className={p.people}>
          {PEOPLE.map((who, i) => (
            <span key={who} className={p.face} style={nth(i)}>
              {who}
            </span>
          ))}
          <span className={`${p.face} ${p.hosted}`} style={nth(PEOPLE.length)}>
            <BrandMark brand={Brand.ClaudeCode} size={11} />
          </span>
        </span>
      </div>
      <ul className={p.teamTasks}>
        <li style={nth(0)}>
          {/* oxlint-disable-next-line althar/worded -- a made-up person’s initials */}
          <span className={p.owner}>AK</span>
          <span className={p.teamTask}>{t.refunds}</span>
          <LiveDot />
        </li>
        <li style={nth(1)}>
          {/* oxlint-disable-next-line althar/worded -- a made-up person’s initials */}
          <span className={p.owner}>MR</span>
          <span className={p.teamTask}>{t.webhooks}</span>
          <span className={p.teamState}>{t.review}</span>
        </li>
        <li style={nth(2)}>
          <span className={`${p.owner} ${p.hosted}`}>
            <BrandMark brand={Brand.ClaudeCode} size={10} />
          </span>
          <span className={p.teamTask}>{t.payouts}</span>
          <span className={p.teamState}>
            <Icon name="globe" size={11} />
            {t.hosted}
          </span>
        </li>
      </ul>
    </div>
  )
}

const DRAWN: Record<RoadmapPictureKey, () => ReactNode> = {
  installer: Installer,
  trigger: Trigger,
  phone: Phone,
  simulator: Simulator,
  knowledge: Knowledge,
  team: Team,
}

/** A coming thing's picture, filling the frame it's given. */
export function RoadmapPicture({ picture, className }: { picture: RoadmapPictureKey; className?: string }) {
  const Drawn = DRAWN[picture]
  return (
    <div className={cx(p.frame, className)} data-picture={picture} aria-hidden="true">
      <Drawn />
    </div>
  )
}
