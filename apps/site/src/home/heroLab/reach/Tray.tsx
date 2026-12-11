import { Logo } from '@althar/ui/foundations'
import { EdgeSheet } from '@althar/ui/home'
import { type CSSProperties, useRef } from 'react'

import { useStill } from '../../../lib/browser'
import { TerminalWindow } from '../../bodies/kit/Mac'
import { useInView } from '../../bodies/kit/seen'
import { Shot } from '../../bodies/kit/Shot'
import { EDGE_NEEDS, EDGE_WORK, edgeLineOf } from '../../bodies/kit/world'
import x from './Tray.module.css'

/*
 * PROTOTYPE (heroLab): Althar where a system keeps what runs in the
 * background, at the size it is, as each system draws it: in a Mac's menu
 * bar, in Windows' system tray beside the clock, in the tray at the end of
 * a Linux desktop's top bar. A terminal behind, in the system's own window.
 * The pointer comes to Althar's mark, clicks, and the list opens from it
 * (down from a bar along the top, up from Windows' taskbar); it reads down
 * it, clicks the mark again, and it closes, round and round while it's on
 * screen. On a phone, nearer: only the part the list opens into.
 */

export type TraySystem = 'mac' | 'windows' | 'linux'

const none = () => {}

const SHEET = (
  <EdgeSheet
    tone="paper"
    waiting={EDGE_NEEDS.length}
    needs={EDGE_NEEDS.map((call) => edgeLineOf(call, none))}
    work={EDGE_WORK}
    onOpenApp={none}
  />
)

const LABEL: Record<TraySystem, string> = {
  mac: 'Althar in the menu bar: its mark clicked, and the list dropped open under it',
  windows: 'Althar in the system tray beside the clock: its mark clicked, and the list opened over the taskbar',
  linux: 'Althar in the tray at the end of the top bar: its mark clicked, and the list dropped open under it',
}

/** On a phone, the corner the list opens into, from the mark to where the pointer comes from, so the list is whole and reads. */
const NEAR: Record<TraySystem, { x: number; y: number; w: number; h: number }> = {
  mac: { x: 192, y: 0, w: 428, h: 470 },
  windows: { x: 192, y: 130, w: 428, h: 470 },
  linux: { x: 192, y: 0, w: 428, h: 470 },
}

/** What the terminal behind shows. */
const LINES: [string, string][] = [
  ['$', 'bun test refunds'],
  ['', ' ✓ refunds › 409 on a reused key (12 ms)'],
  ['', ' ✓ refunds › retries keep the key (8 ms)'],
  ['', ' ✓ limit › refunds share the partner budget (21 ms)'],
  ['', ''],
  ['', ' 48 pass · 0 fail · 1.21s'],
  ['$', 'git log --oneline -3'],
  ['', 'a91f2c0 Return 409 when a refund key is reused'],
  ['', '7d03e11 Rate-limit refunds like charges'],
  ['', '19ba7f4 Backfill idempotency keys before 1184'],
  ['$', ''],
]

/** The terminal behind, in Windows Terminal's window or GNOME's; a Mac's is the kit's. */
function Term({ system, style }: { system: Exclude<TraySystem, 'mac'>; style: CSSProperties }) {
  const prompt = system === 'windows' ? 'PS>' : '$'
  return (
    <div className={x.term} data-system={system} style={style}>
      {system === 'windows' ? (
        <div className={x.termBar}>
          <span className={x.tab}>tally-api</span>
          <span className={x.plus}>+</span>
          <span className={x.controls}>
            <i className={x.min} />
            <i className={x.max} />
            <i className={x.close} />
          </span>
        </div>
      ) : (
        <div className={x.termBar}>
          <span className={x.title}>tally-api</span>
          <i className={x.shut} />
        </div>
      )}
      <div className={x.termBody}>
        {LINES.map(([p, l], i) => (
          <span key={i}>
            {p && <b>{p === '$' ? prompt : p} </b>}
            {l}
            {i === LINES.length - 1 && <em />}
          </span>
        ))}
      </div>
    </div>
  )
}

/** Althar's mark, where the system keeps it, with what waits counted as a dot. */
const Mark = () => (
  <span className={x.mark}>
    <Logo size={14} />
    <i />
  </span>
)

/** The bar the system keeps it in: a Mac's menu bar, GNOME's top bar, Windows' taskbar. */
function Bar({ system }: { system: TraySystem }) {
  if (system === 'mac')
    return (
      <div className={x.bar}>
        <span className={x.menus}>
          <span>Shell</span>
          <span>Edit</span>
          <span>View</span>
          <span>Window</span>
          <span>Help</span>
        </span>
        <span className={x.status}>
          <Mark />
          <i className={x.control} />
          <i className={x.wifi} />
          <i className={x.battery} />
          <span className={x.clock}>Thu 14:02</span>
        </span>
      </div>
    )
  if (system === 'linux')
    return (
      <div className={x.bar}>
        <span className={x.spaces}>
          <i />
          <i />
          <i />
        </span>
        <span className={x.date}>Thu 11 Dec 14:02</span>
        <span className={x.status}>
          <Mark />
          <span className={x.pill}>
            <i className={x.wifi} />
            <i className={x.volume} />
            <i className={x.battery} />
            <i className={x.power} />
          </span>
        </span>
      </div>
    )
  return (
    <div className={x.bar}>
      <span className={x.apps}>
        <i className={x.start} />
        <i className={x.search} />
        <i className={x.app} />
        <i className={x.app} data-on="" />
      </span>
      <span className={x.status}>
        <i className={x.chevron} />
        <Mark />
        <span className={x.pill}>
          <i className={x.wifi} />
          <i className={x.volume} />
          <i className={x.battery} />
        </span>
        <span className={x.clock}>
          <span>14:02</span>
          <span>11/12/2026</span>
        </span>
        <i className={x.bell} />
      </span>
    </div>
  )
}

export function Tray({ system }: { system: TraySystem }) {
  const ref = useRef<HTMLDivElement>(null)
  const seen = useInView(ref, 0.35)
  const still = useStill()
  return (
    <div ref={ref} className={x.scene}>
      <Shot w={620} h={600} phone={NEAR[system]} maxScale={1} label={LABEL[system]} frame={x.frame}>
        <div key={system} className={x.corner} data-system={system} data-on={seen || still || undefined} data-still={still || undefined}>
          <Bar system={system} />
          {system === 'mac' ? (
            <TerminalWindow style={{ left: -160, top: 74, width: 560, height: 470 }} />
          ) : (
            <Term
              system={system}
              style={
                system === 'windows' ? { left: -150, top: 70, width: 560, height: 420 } : { left: -160, top: 74, width: 560, height: 470 }
              }
            />
          )}
          <div className={x.drop}>{SHEET}</div>
          <svg className={x.cursor} viewBox="0 0 18 24" width="18" height="24" aria-hidden="true">
            <path d="M1 1v19.5l5-4.6 3.3 7.3 3.1-1.4-3.2-7.1H16z" fill="#000" stroke="#fff" strokeWidth="1.4" strokeLinejoin="round" />
          </svg>
        </div>
      </Shot>
    </div>
  )
}
