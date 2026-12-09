import { Icon } from '../../foundations/Icon/Icon'
import { cx } from '../../lib/dom/cx'
import { Button } from '../../primitives/Button/Button'
import { Code } from '../../primitives/Code/Code'
import { CopyButton } from '../../primitives/CopyButton/CopyButton'
import { Caret, Disclosure, DisclosureTrigger, Fold } from '../../primitives/Fold/Fold'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import { Spinner } from '../../primitives/Spinner/Spinner'
import s from './Computers.module.css'

/*
 * A worker that can't reach its workspace, said where the person meets it: at the head of the worker's view in Computers,
 * and where adding one ends. A worker calls its workspace, never the other way round, so what it found is the worker's own
 * word: what it can't reach, why where it can tell (another network, no Tailscale), and the likelier fix first with
 * the line that does it, then the other. What it tried, each of the workspace's addresses with what came back, folds away
 * under it, for whoever wants it. Drawn as the workers' update strip is, flat on the sheet; red where it can't reach,
 * quiet where it only hasn't been heard from yet.
 */

/** One of the workspace's addresses as the worker tried it: what it is (Wi-Fi, Tailscale, its name), and what came back. */
export interface WorkerReachTried {
  address: string
  via: string
  said: string
  answered: boolean
}

/** A way to fix it: what to do, a line on it, and the command that does it, to copy. */
export interface WorkerReachWay {
  title: string
  body?: string | undefined
  command?: string | undefined
}

/** Why a worker isn't connected to its workspace, and what to do, as the window words it. */
export interface WorkerReachView {
  /** hermes-box can't reach This Mac. */
  title: string
  /** Why, where it can say: It's on another network, 10.0.4.x, without Tailscale. */
  line?: string | undefined
  /** The likelier first. */
  ways: readonly WorkerReachWay[]
  /** Each address it tried; none where it couldn't be asked. */
  tried?: readonly WorkerReachTried[] | undefined
  /** It can't reach (red), or it hasn't been heard from yet (quiet). */
  tone?: 'failed' | 'waiting' | undefined
  /** Its check runs again now. */
  checking?: boolean | undefined
  /** When it last checked, or why it couldn't: Checked at 11:32. */
  note?: string | undefined
}

export interface WorkerReachText {
  checkAgain: string
  checking: string
  tried: string
}

export const workerReachText: WorkerReachText = {
  checkAgain: 'Check again',
  checking: 'Checking…',
  tried: 'What it tried',
}

/** The line that does a way, to copy. */
function Line({ value }: { value: string }) {
  return (
    <span className={s.lineToRun}>
      <Code className={s.lineToRunText}>{value}</Code>
      <CopyButton value={value} ghost />
    </span>
  )
}

/** Each address it tried, what it is, and what came back: answered in green, the rest in the danger colour. */
export function WorkerReachList({ tried, className }: { tried: readonly WorkerReachTried[]; className?: string | undefined }) {
  return (
    <ul className={cx(s.tried, className)}>
      {tried.map((one) => (
        <li key={one.address} data-answered={one.answered}>
          <span className={s.triedMark} aria-hidden="true">
            <Icon name={one.answered ? 'check' : 'close'} size={11} />
          </span>
          <span className={s.triedAddress}>{one.address}</span>
          <span className={s.triedVia}>{one.via}</span>
          <span className={s.triedSaid}>{one.said}</span>
        </li>
      ))}
    </ul>
  )
}

export function WorkerReachStrip({
  reach,
  onCheck,
  className,
  text,
}: {
  reach: WorkerReachView
  /** Asks the worker again whether it reaches its workspace; without it, no Check again. */
  onCheck?: (() => void) | undefined
  className?: string | undefined
  text?: Partial<WorkerReachText> | undefined
}) {
  const t = { ...workerReachText, ...text }
  const tried = reach.tried ?? []
  return (
    <section className={cx(s.reach, className)} aria-label={reach.title}>
      <div className={s.reachHead} data-tone={reach.tone ?? 'failed'}>
        <span className={s.reachTile} aria-hidden="true">
          {reach.checking === true ? <Spinner size="small" /> : <Icon name={reach.tone === 'waiting' ? 'clock' : 'unlinked'} size={16} />}
        </span>
        <span className={s.updateText} aria-live="polite">
          <span className={s.updateTitle}>{reach.title}</span>
          {reach.line !== undefined && <span className={s.reachLine}>{reach.line}</span>}
        </span>
        {onCheck !== undefined && (
          <span className={s.updateEnd}>
            <Button variant="signal" size="small" onClick={onCheck} disabled={reach.checking === true}>
              {reach.checking === true ? t.checking : t.checkAgain}
            </Button>
          </span>
        )}
      </div>
      {(reach.ways.length > 0 || tried.length > 0 || reach.note !== undefined) && (
        <div className={s.reachBody}>
          {reach.ways.length > 0 && (
            <ol className={s.ways}>
              {reach.ways.map((way) => (
                <li key={way.title}>
                  <span className={s.wayTitle}>{way.title}</span>
                  {way.body !== undefined && <span className={s.addressHint}>{way.body}</span>}
                  {way.command !== undefined && <Line value={way.command} />}
                </li>
              ))}
            </ol>
          )}
          {tried.length > 0 && (
            <Disclosure className={s.reachFold}>
              <DisclosureTrigger>
                <LinkButton className={s.byHandTrigger}>
                  {t.tried}
                  <Caret />
                </LinkButton>
              </DisclosureTrigger>
              <Fold bleed={false}>
                <div className={s.reachFoldBody}>
                  <WorkerReachList tried={tried} />
                </div>
              </Fold>
            </Disclosure>
          )}
          {reach.note !== undefined && <span className={s.checkNote}>{reach.note}</span>}
        </div>
      )}
    </section>
  )
}
