import { cx } from '../../lib/dom/cx'
import { Icon } from '../../foundations/Icon/Icon'
import { Spinner } from '../../primitives/Spinner/Spinner'
import s from './RelayWire.module.css'

/*
 * The relay, drawn as Connect a workspace draws a connection: this computer, Althar's relay and your phone (a worker, at Add
 * a worker's foot) on a dotted board, joined by lines drawn as the link stands. Pencilled while it isn't on; marching
 * from the computer while it links; inked, with work travelling along both lines, once it's on; broken where it stopped, in the danger colour where
 * another computer took its place with a copy of its key. As a card's head (`card`), a band's picture (`band`) or a
 * dialog's line (`mini`): only the card has room for names, so the others draw the three by their marks. Decoration:
 * the words beside it say what it shows. With motion reduced, nothing travels.
 */

/** How the link stands, as drawn. */
export type WireStage = 'off' | 'connecting' | 'on' | 'stopped' | 'copied'
export type WireSize = 'card' | 'band' | 'mini'

export interface RelayWireText {
  relay: string
  linking: string
  displaced: string
  endToEnd: string
  anywhere: string
  wifiOnly: string
  linked: string
  yourPhone: string
  yourWorker: string
  networkOnly: string
}

export const relayWireText: RelayWireText = {
  relay: 'Althar’s relay',
  linking: 'linking',
  displaced: 'displaced',
  endToEnd: 'end to end',
  anywhere: 'Anywhere',
  wifiOnly: 'On its Wi-Fi only',
  linked: 'Linked',
  yourPhone: 'Your phone',
  yourWorker: 'Your worker',
  networkOnly: 'On its network only',
}

export interface RelayWireProps {
  readonly stage: WireStage
  readonly size?: WireSize
  /** This computer: its name, and where it answers on its own network. */
  readonly here: { readonly name: string; readonly where?: string }
  /** The phone paired with it, where one is; else "Your phone", pencilled. */
  readonly phone?: string | undefined
  /** What reaches it at the far end: a phone, or a worker where it's drawn at Add a worker's foot. */
  readonly far?: 'phone' | 'worker'
  readonly text?: Partial<RelayWireText>
  readonly className?: string
}

function Line({ stage, broken }: { stage: 'draft' | 'checking' | 'connected' | 'broken'; broken?: boolean }) {
  return (
    <svg className={s.line} data-stage={stage} viewBox="0 0 100 12" preserveAspectRatio="none" aria-hidden="true">
      {broken === true ? (
        <>
          <line x1="0" y1="6" x2="38" y2="6" vectorEffect="non-scaling-stroke" />
          <line x1="62" y1="6" x2="100" y2="6" vectorEffect="non-scaling-stroke" />
        </>
      ) : (
        <line x1="0" y1="6" x2="100" y2="6" vectorEffect="non-scaling-stroke" />
      )}
      {stage === 'connected' && <line className={s.comet} x1="0" y1="6" x2="100" y2="6" vectorEffect="non-scaling-stroke" />}
    </svg>
  )
}

export function RelayWire({ stage, size = 'card', here, phone, far = 'phone', text, className }: RelayWireProps) {
  const t = { ...relayWireText, ...text }
  const named = size === 'card'
  const on = stage === 'on'
  const broken = stage === 'stopped' || stage === 'copied'
  const left = on ? 'connected' : stage === 'connecting' ? 'checking' : broken ? 'broken' : 'draft'
  const label = stage === 'connecting' ? t.linking : stage === 'copied' ? t.displaced : null
  return (
    <div className={cx(s.frame, className)} data-size={size} aria-hidden="true">
      <div className={s.board} data-size={size} data-stage={stage}>
        <span className={s.card} data-here="">
          <span className={s.glyph}>
            <Icon name="computer" size={size === 'mini' ? 11 : 15} />
          </span>
          {named && (
            <span className={s.words}>
              <span className={s.name}>{here.name}</span>
              <span className={s.where}>{on ? t.linked : (here.where ?? '')}</span>
            </span>
          )}
        </span>
        <span className={s.wire}>
          {named && label !== null && <span className={s.how}>{label}</span>}
          <Line stage={left} broken={broken} />
        </span>
        <span className={s.node}>
          {stage === 'connecting' ? (
            <Spinner size="small" />
          ) : (
            <Icon name={broken ? 'problem' : 'globe'} size={size === 'mini' ? 11 : 15} />
          )}
          {named && <span className={s.nodeName}>{t.relay}</span>}
        </span>
        <span className={s.wire}>
          {named && on && <span className={s.how}>{t.endToEnd}</span>}
          <Line stage={on ? 'connected' : 'draft'} />
        </span>
        <span className={s.card} data-pencil={on ? undefined : ''}>
          <span className={s.glyph}>
            <Icon name={far} size={size === 'mini' ? 11 : 15} />
          </span>
          {named && (
            <span className={s.words}>
              <span className={s.name}>{far === 'worker' ? t.yourWorker : (phone ?? t.yourPhone)}</span>
              <span className={s.where}>{on ? t.anywhere : far === 'worker' ? t.networkOnly : t.wifiOnly}</span>
            </span>
          )}
        </span>
      </div>
    </div>
  )
}
