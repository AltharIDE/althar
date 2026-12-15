import { Icon } from '../../foundations/Icon/Icon'
import { cx } from '../../lib/dom/cx'
import { Code } from '../../primitives/Code/Code'
import { CopyButton } from '../../primitives/CopyButton/CopyButton'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { Spinner } from '../../primitives/Spinner/Spinner'
import s from './Computers.module.css'

/*
 * A worker the person removed, and what came of it taking itself off its computer (apps/worker/src/uninstall.rs), at the
 * head of Computers' workers once its sheet has closed. Found out over SSH where the window may reach it: whether all of
 * it went; where the sandbox's AppArmor rule stays, which only root takes away, the line an administrator runs there; and
 * where more of it stays, or it couldn't be found out, the line that takes it off, run there. Each line is the window's
 * own (`UNINSTALL`, `UNINSTALL_RULE` in Computers.tsx), never words the computer sent. Drawn as the reach strip is, flat on
 * the sheet: quiet while it is found out, green once it is gone, red where something is left to do.
 */

/** What a worker's uninstall left, by its own line to run there, as `UNINSTALL` in Computers.tsx says it. */
export interface WorkerRemovedView {
  id: string
  name: string
  /**
   * `asking` while it is found out; `gone`, nothing of it stays; `stays`, some of it does (`stays`, its paths); `later`,
   * it does so once it next reaches its home, as this window can't ask it; `elsewhere`, its computer is set up as another
   * worker now, and nothing there was touched; `off`, SSH can't reach it from here; `unknown`, it couldn't be found out.
   */
  state: 'asking' | 'gone' | 'stays' | 'later' | 'elsewhere' | 'off' | 'unknown'
  stays?: readonly string[] | undefined
  /** The sandbox's AppArmor rule stays, which only an administrator takes away there. */
  rule?: boolean | undefined
}

export interface WorkerRemovedText {
  asking: (name: string) => string
  gone: (name: string) => string
  goneLine: string
  /** Gone but for the sandbox's rule. */
  ruleStays: (name: string) => string
  ruleLine: string
  stays: (name: string) => string
  staysLine: string
  thenRule: string
  later: (name: string, home: string) => string
  elsewhere: (name: string) => string
  elsewhereLine: string
  off: (name: string) => string
  offLine: (home: string) => string
  unknown: (name: string) => string
  unknownLine: string
  dismiss: string
}

export const workerRemovedText: WorkerRemovedText = {
  asking: (name) => `Taking ${name} off its computer…`,
  gone: (name) => `${name} is off its computer`,
  goneLine: 'Its agents stay signed in there.',
  ruleStays: (name) => `${name} is off its computer, but for its sandbox rule`,
  ruleLine: 'Only an administrator can take away the AppArmor rule its setup added. Run this there:',
  stays: (name) => `Some of ${name} stays on its computer`,
  staysLine: 'Run this there, as the worker’s own login:',
  thenRule: 'Then, as an administrator:',
  later: (name, home) => `${name} takes itself off its computer once it next reaches ${home}`,
  elsewhere: (name) => `${name}’s computer is set up as another worker now`,
  elsewhereLine: 'So nothing there was touched.',
  off: (name) => `Couldn’t reach ${name} over SSH to see it go`,
  offLine: (home) => `It takes itself off once it next reaches ${home}. To do it now, run this there:`,
  unknown: (name) => `Couldn’t tell whether ${name} is off its computer`,
  unknownLine: 'To make sure, run this there:',
  dismiss: 'Dismiss',
}

/** A line to run there, to copy. */
function Line({ value }: { value: string }) {
  return (
    <span className={s.lineToRun}>
      <Code className={s.lineToRunText}>{value}</Code>
      <CopyButton value={value} ghost />
    </span>
  )
}

export function WorkerRemovedStrip({
  removed,
  home,
  uninstall,
  administrator,
  onDismiss,
  className,
  text,
}: {
  removed: WorkerRemovedView
  home: string
  /** The line that takes a worker off its computer, run there as its login. */
  uninstall: string
  /** The line that takes the sandbox's AppArmor rule away, run there by its administrator. */
  administrator: string
  onDismiss?: (() => void) | undefined
  className?: string | undefined
  text?: Partial<WorkerRemovedText> | undefined
}) {
  const t = { ...workerRemovedText, ...text }
  const { name, state } = removed
  const stays = removed.stays ?? []
  const rule = removed.rule === true && (state === 'gone' || state === 'stays')
  const onlyRule = state === 'gone' && rule
  const tone =
    state === 'asking' || state === 'later' ? 'waiting' : (state === 'gone' && !onlyRule) || state === 'elsewhere' ? 'ok' : 'failed'
  const title =
    state === 'asking'
      ? t.asking(name)
      : state === 'gone'
        ? onlyRule
          ? t.ruleStays(name)
          : t.gone(name)
        : state === 'stays'
          ? t.stays(name)
          : state === 'later'
            ? t.later(name, home)
            : state === 'elsewhere'
              ? t.elsewhere(name)
              : state === 'off'
                ? t.off(name)
                : t.unknown(name)
  const line =
    state === 'gone'
      ? onlyRule
        ? t.ruleLine
        : t.goneLine
      : state === 'stays'
        ? t.staysLine
        : state === 'later' || state === 'off'
          ? t.offLine(home)
          : state === 'unknown'
            ? t.unknownLine
            : state === 'elsewhere'
              ? t.elsewhereLine
              : undefined
  // Its own line to run there, where more than the rule stays or it can't be told; the administrator's after it.
  const runs = state === 'stays' || state === 'later' || state === 'off' || state === 'unknown'
  return (
    <section className={cx(s.reach, className)} aria-label={title}>
      <div className={s.reachHead} data-tone={tone}>
        <span className={s.reachTile} aria-hidden="true">
          {state === 'asking' ? (
            <Spinner size="small" />
          ) : (
            <Icon name={tone === 'ok' ? 'check' : tone === 'waiting' ? 'clock' : 'problem'} size={16} />
          )}
        </span>
        <span className={s.updateText} aria-live="polite">
          <span className={s.updateTitle}>{title}</span>
          {line !== undefined && <span className={s.reachLine}>{line}</span>}
        </span>
        {onDismiss !== undefined && state !== 'asking' && (
          <span className={s.updateEnd}>
            <IconButton icon="close" label={t.dismiss} size="small" onClick={onDismiss} />
          </span>
        )}
      </div>
      {(runs || rule) && (
        <div className={s.reachBody}>
          {state === 'stays' && stays.length > 0 && (
            <ul className={s.removedStays}>
              {stays.map((path) => (
                <li key={path}>
                  <Code>{path}</Code>
                </li>
              ))}
            </ul>
          )}
          {runs && <Line value={uninstall} />}
          {runs && rule && <span className={s.addressHint}>{t.thenRule}</span>}
          {rule && <Line value={administrator} />}
        </div>
      )}
    </section>
  )
}
