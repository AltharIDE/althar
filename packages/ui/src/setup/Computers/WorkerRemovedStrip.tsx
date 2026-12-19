import { type Words, words } from '@althar/words'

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
   * it does so once it next reaches its workspace, as this window can't ask it; `elsewhere`, its computer is set up as another
   * worker now, and nothing there was touched; `off`, SSH can't reach it from here; `unknown`, it couldn't be found out.
   */
  state: 'asking' | 'gone' | 'stays' | 'later' | 'elsewhere' | 'off' | 'unknown'
  stays?: readonly string[] | undefined
  /** The sandbox's AppArmor rule stays, which only an administrator takes away there. */
  rule?: boolean | undefined
}

export type WorkerRemovedText = Words['kit']['setup']['workerRemoved']

export const workerRemovedText: WorkerRemovedText = words.kit.setup.workerRemoved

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
  workspace,
  uninstall,
  administrator,
  onDismiss,
  className,
  text,
}: {
  removed: WorkerRemovedView
  workspace: string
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
            ? t.later(name, workspace)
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
          ? t.offLine(workspace)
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
