import { useState } from 'react'

import { BrandMark, Icon } from '@althar/ui/foundations'
import { Button, Dialog, Problem, VisuallyHidden } from '@althar/ui/primitives'
import {
  serverTilesText,
  SettingDrill,
  SettingGroup,
  SettingItem,
  SettingItems,
  SettingList,
  SettingRow,
  SettingSwitch,
  skillTilesText,
  type ToolAgentView,
  type ToolSyncChange,
  type ToolSyncModel,
} from '@althar/ui/setup'

import c from './ToolSections.module.css'
import { toolText } from './ToolItem'

/*
 * The person's agents outside Althar, at the foot of MCP servers and of Skills: Same servers everywhere (or skills),
 * a switch whose why is under its ⓘ. Turning the servers' on says first what each agent gets and what it leaves alone;
 * the skills' only link, so theirs turns on at once. Turning either off asks whether what it copied or linked stays.
 * While it has changed something in the servers, What it changed counts it, and opens in place of the page to each
 * change with its Undo, or Put it back for one taken out.
 */

/** The key of What it changed, as it opens in place of the page and focus comes back to it. */
export const CHANGES = 'what-it-changed'

const t = serverTilesText
const and = t.and

const nameOf = (agents: readonly ToolAgentView[], id: string) => agents.find((one) => one.id === id)?.name ?? id

/** A change in words: You added notion to Claude Code. Copied to Codex and OpenCode. */
const said = (change: ToolSyncChange, agents: readonly ToolAgentView[]) =>
  change.kind === 'copied'
    ? t.copied(change.name, nameOf(agents, change.from), and(change.to.map((id) => nameOf(agents, id))))
    : t.tookOut(change.name, nameOf(agents, change.from))

export interface SameEverywhereProps {
  kind: 'server' | 'skill'
  sync: ToolSyncModel
  agents: readonly ToolAgentView[]
  /** On; or off, with what it copied left in or taken back out. */
  onSync: (on: boolean, takeBack: boolean) => void
  /** Opens What it changed in place of the page. */
  onChanges?: () => void
}

/** Same servers (or skills) everywhere, What it changed while it changed something, and the questions on the way on and off. */
export function SameEverywhere({ kind, sync, agents, onSync, onChanges }: SameEverywhereProps) {
  const [asking, setAsking] = useState<'on' | 'off' | null>(null)
  const words = kind === 'server' ? serverTilesText : skillTilesText
  const kept = (sync.changes ?? []).filter((one) => !one.undone)
  const latest = kept[0]
  const added = sync.targets.reduce((sum, target) => sum + target.adds.length, 0)
  const errors = sync.errors ?? []
  const shut = () => setAsking(null)
  const off = (takeBack: boolean) => {
    shut()
    onSync(false, takeBack)
  }
  return (
    <SettingGroup title={toolText.outside} headingLevel={2}>
      <SettingList>
        <SettingSwitch
          title={words.same}
          more={kind === 'server' ? toolText.servers.sameNote : toolText.skills.sameNote}
          checked={sync.on}
          // The servers' says first what it writes where; the skills' only links, so it goes on at once.
          onChange={(on) => (!on ? setAsking('off') : kind === 'server' ? setAsking('on') : onSync(true, false))}
        />
        {kind === 'server' && latest !== undefined && onChanges !== undefined && (
          <SettingRow title={`${t.changed} · ${kept.length}`} note={`${latest.at} · ${said(latest, agents)}`}>
            {(ids) => (
              <Button
                variant="quiet"
                size="small"
                data-back={CHANGES}
                aria-label={`${toolText.show} ${t.changed.toLowerCase()}`}
                {...(ids.describedBy === undefined ? {} : { 'aria-describedby': ids.describedBy })}
                onClick={onChanges}
              >
                {toolText.show}
              </Button>
            )}
          </SettingRow>
        )}
      </SettingList>
      {errors.length > 0 && <Problem className={c.failedLoad}>{errors.join(' ')}</Problem>}
      {asking === 'on' && (
        <Dialog
          title={t.keepTitle}
          description={`${t.keepWhat} ${t.keepLater}`}
          width={600}
          onClose={shut}
          actions={
            <>
              <Button variant="quiet" onClick={shut}>
                {t.cancel}
              </Button>
              <Button
                variant="signal"
                onClick={() => {
                  shut()
                  onSync(true, false)
                }}
              >
                {t.turnOn}
              </Button>
            </>
          }
        >
          <div className={c.asked}>
            {sync.targets.length > 0 && (
              <ul className={c.targets}>
                {sync.targets.map((target) => {
                  const agent = agents.find((one) => one.id === target.agent)
                  return (
                    <li key={target.agent} className={c.target}>
                      <span className={c.targetMark} aria-hidden="true">
                        {agent?.brand === undefined ? <Icon name="plug" size={13} /> : <BrandMark brand={agent.brand} size={13} />}
                      </span>
                      <span className={c.targetName}>{agent?.name ?? target.agent}</span>
                      <code className={c.targetWhere}>{target.where}</code>
                      <span className={c.targetAdds}>{target.adds.length === 0 ? t.nothingToAdd : t.adds(and(target.adds))}</span>
                    </li>
                  )
                })}
              </ul>
            )}
            <div className={c.leaves}>
              <span className={c.leavesLabel}>{t.leaves}</span>
              <ul className={c.leaveList}>
                {t.leave.map((line) => (
                  <li key={line}>{line}</li>
                ))}
              </ul>
              <p className={c.quiet}>{t.copy}</p>
            </div>
          </div>
        </Dialog>
      )}
      {asking === 'off' && (
        <Dialog
          title={words.offTitle}
          description={words.offWhat(added)}
          onClose={shut}
          actions={
            <>
              <Button variant="quiet" onClick={shut}>
                {words.cancel}
              </Button>
              <Button variant="quiet" onClick={() => off(true)}>
                {words.takeBack}
              </Button>
              <Button onClick={() => off(false)}>{words.keepThem}</Button>
            </>
          }
        />
      )}
    </SettingGroup>
  )
}

/** What it changed, opened in place of the page: each change, newest first, with its Undo or Put it back. */
export function SyncChanges({
  changes,
  agents,
  back,
  onBack,
  onUndo,
}: {
  changes: readonly ToolSyncChange[]
  agents: readonly ToolAgentView[]
  /** The page's name, where the way back goes. */
  back: string
  onBack: () => void
  onUndo: (id: string) => void
}) {
  return (
    <SettingDrill title={t.changed} back={back} aside={String(changes.filter((one) => !one.undone).length)} onBack={onBack}>
      <SettingItems label={t.changed}>
        {changes.map((change) => (
          <SettingItem
            key={change.id}
            icon={change.kind === 'copied' ? 'copy' : 'remove'}
            name={
              change.undone ? (
                <span className={c.struck}>
                  <VisuallyHidden>{t.undone}: </VisuallyHidden>
                  {said(change, agents)}
                </span>
              ) : (
                said(change, agents)
              )
            }
            detail={change.at}
            {...(change.undone
              ? {}
              : {
                  control: (
                    <Button variant="quiet" size="small" onClick={() => onUndo(change.id)}>
                      {change.kind === 'copied' ? t.undo : t.putBack}
                    </Button>
                  ),
                })}
          />
        ))}
      </SettingItems>
    </SettingDrill>
  )
}
