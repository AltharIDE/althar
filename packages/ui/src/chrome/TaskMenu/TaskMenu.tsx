import { type ReactElement, useRef } from 'react'

import { Menu, MenuItem, MenuRadioGroup, MenuRadioItem, MenuSegments, MenuSeparator, MenuSwitchItem } from '../../primitives/Menu/Menu'
import { Icon } from '../../foundations/Icon/Icon'
import { ChromeButton } from '../ChromeButton/ChromeButton'
import s from './TaskMenu.module.css'

/*
 * What you can do with a task as a whole, from its bar, by intent. First what
 * moves it on where it stands (start its plan now or change who does it, make a
 * prototype or a chat a change, mark its draft pull request ready, resume it, reopen it) and what
 * you do with it (rename it, open its folder in an editor, attach a pull
 * request it didn't open). Then its own two settings, changed in place:
 * whether its lead resolves a conflict with the default branch on its own,
 * as its project says or otherwise, and whether everything its agents ask is
 * allowed. Last, what stops or ends it: stop it, and abandon it, grey among
 * the rest until pointed at. Each item is there when its callback is, and the
 * consumer gives only those that apply where the task stands, so the menu
 * never offers what the task can't do. With nothing to offer, there is no
 * button.
 *
 * Every row is one line; what it does shows at the menu's foot while it is
 * highlighted, and is its description, since none of them is undone by
 * pressing it again. Stopping a task is not interrupting its lead: the
 * composer's square stops one turn and the task keeps going; this stops every
 * agent on it until you resume it.
 *
 * Where the home has workers, where it runs is one choice among them: picking
 * another place moves it there, its work coming along, once its lead's turn
 * ends; a place that can't take it now is there, greyed, with why.
 *
 * Where the task resolves conflicts otherwise than its project, a dot on the
 * button says so, and its tooltip how; otherwise nothing shows of it until the
 * menu opens. Where its project allows everything, the task's switch shows on,
 * held, and opens the project's rules, where that is changed.
 */

/** Whether a task's lead resolves conflicts on its own: as its project says, or, otherwise than it, unasked or when asked. */
export type TaskConflicts = 'project' | 'on' | 'off'

export interface TaskMenuText {
  trigger: string
  label: string
  /** Opening the folder, in the editor named. */
  open: (editor: string) => string
  rename: string
  /** Copies a link that opens Althar on the task (althar://task). */
  copyLink: string
  startNow: string
  /** Takes its plan out of the line, or stops its countdown, until it is started. */
  hold: string
  changeTeam: string
  /** Makes it a change in one move: a reviewer on, and a pull request to end in; and what that does, at the menu's foot. */
  makeChange: string
  makeChangeAbout: string
  markReady: string
  attach: string
  /** Its parts kept as a preset of the person's own (a task is a conversation plus parts). */
  savePreset: string
  /** A chat moved off Scratch to the board, or a task to Scratch. */
  toBoard: string
  toScratch: string
  stop: string
  resume: string
  abandon: string
  /** For a merged task, which abandons only what came after its pull request. */
  abandonMergedAbout: string
  reopen: string
  conflicts: string
  /** Going by the project, with what the project says now. */
  conflictsProject: (on: boolean) => string
  conflictsOn: string
  conflictsOff: string
  /** On the button, where the task says otherwise than its project. */
  conflictsHint: (on: boolean) => string
  /** Allowing everything its agents ask on the task: the switch, what it leaves out, and, while its project allows everything, where that is changed. */
  allowAll: string
  allowAllAbout: string
  allowAllHeld: string
  /** The branch its work goes into (ADR-093): the word before it, and what choosing it does, at the menu's foot. */
  into: string
  intoAbout: string
  /** Where it runs (ADR-103): the group's heading, and what picking another place does, at the menu's foot. */
  runsOn: string
  runsOnAbout: string
}

export const taskMenuText: TaskMenuText = {
  trigger: 'More for this task',
  label: 'This task',
  open: (editor) => `Open in ${editor}`,
  rename: 'Rename',
  copyLink: 'Copy link',
  startNow: 'Start now',
  hold: 'Hold',
  changeTeam: 'Change the team…',
  makeChange: 'Make it a change',
  makeChangeAbout: 'Adds a reviewer and a pull request. Ship reviews it, then opens the pull request.',
  markReady: 'Mark ready for review',
  attach: 'Attach a pull request…',
  savePreset: 'Save as preset',
  toBoard: 'Move to the board',
  toScratch: 'Move to Scratch',
  stop: 'Stop the task',
  resume: 'Resume',
  abandon: 'Abandon',
  abandonMergedAbout: 'Its pull request stays merged.',
  reopen: 'Reopen',
  conflicts: 'Resolve conflicts automatically',
  conflictsProject: (on) => `Project (${on ? 'on' : 'off'})`,
  conflictsOn: 'On',
  conflictsOff: 'Off',
  conflictsHint: (on) => `Resolve conflicts automatically: ${on ? 'on' : 'off'}`,
  allowAll: 'Allow everything on this task',
  allowAllAbout: 'Except what can’t be undone.',
  allowAllHeld: 'On for the project, in its Rules',
  into: 'Into',
  intoAbout: 'Its pull request goes into this branch. Copies its name.',
  runsOn: 'Runs on',
  runsOnAbout: 'Moves it there once its lead’s turn ends, with its work.',
}

/** A place a task can run: the home, or one of its workers, with how it stands, and greyed where it can't take the task now. */
export interface TaskPlaceOption {
  readonly value: string
  readonly label: string
  readonly hint?: string
  readonly disabled?: boolean
}

export interface TaskMenuProps {
  /** The branch its work goes into, where it isn't the default (ADR-093): first, said and copied when chosen. */
  toward?: string
  /** Renames it, in any state: the consumer turns its title into a field. */
  onRename?: () => void
  /** Copies a link that opens Althar on the task: the consumer copies it and says so at once. */
  onCopyLink?: () => void
  /** Opens the task's folder in `editor`, the one its files open in. */
  onOpen?: () => void
  /** The editor it opens in, by name. */
  editor?: string
  /** Starts its plan now, while it waits to start. */
  onStartNow?: () => void
  /** Holds its plan until it is started, while it counts down or waits for a free agent: it leaves the line. */
  onHold?: () => void
  /** Changes who does its plan's steps, while nothing of it has begun: the consumer opens the team. */
  onChangeTeam?: () => void
  /** Makes a prototype, a chat or a quick task a change: a reviewer on, and a pull request to end in. */
  onMakeChange?: () => void
  /** Marks its draft pull request ready for review. */
  onMarkReady?: () => void
  /** Attaches it to an open pull request it didn't open; the consumer asks which. */
  onAttach?: () => void
  /** Saves its parts, team and the start of its brief as a preset. */
  onSavePreset?: () => void
  /** Moves it between Scratch and the board: `to` says which way. */
  shelf?: { readonly to: 'scratch' | 'board'; readonly onMove: () => void }
  onStop?: () => void
  onResume?: () => void
  /** Abandons it; the consumer asks first, since it settles the task. */
  onAbandon?: () => void
  /** Its change merged: abandoning it leaves out only the commits after it, and it stays merged. */
  merged?: boolean
  onReopen?: () => void
  /**
   * Whether its lead resolves a conflict on its own: the task's choice, what
   * its project says (`project`), and changing it. Given while it is open.
   */
  conflicts?: { readonly choice: TaskConflicts; readonly project: boolean; readonly onChange: (choice: TaskConflicts) => void }
  /**
   * Whether everything its agents ask is allowed, short of what its project
   * never allows: by its own switch (`on`), changed here, or by its
   * project's (`project`), which holds over it. Given while it is open.
   */
  allowEverything?: { readonly on: boolean; readonly project: boolean; readonly onChange: (on: boolean) => void }
  /** Opens its project's rules: where its project allows everything, the task's held switch opens them. */
  onRules?: () => void
  /** Where it runs, among the home and its workers: picking another moves it there. Given where it has somewhere to go. */
  runsOn?: { readonly value: string; readonly places: ReadonlyArray<TaskPlaceOption>; readonly onMove: (place: string) => void }
  open?: boolean
  defaultOpen?: boolean
  onOpenChange?: (open: boolean) => void
  text?: Partial<TaskMenuText>
}

/** Onto the clipboard, where there is one; nothing said where it refuses, as the name is still in the menu. */
const copy = (text: string) => navigator.clipboard?.writeText(text).catch(() => undefined)

const present = (item: ReactElement | false | undefined | null): item is ReactElement => Boolean(item)

export function TaskMenu({
  toward,
  onRename,
  onCopyLink,
  onOpen,
  editor,
  onStartNow,
  onHold,
  onChangeTeam,
  onMakeChange,
  onMarkReady,
  onAttach,
  onSavePreset,
  shelf,
  onStop,
  onResume,
  onAbandon,
  merged = false,
  onReopen,
  conflicts,
  allowEverything,
  onRules,
  runsOn,
  open,
  defaultOpen,
  onOpenChange,
  text,
}: TaskMenuProps) {
  const t = { ...taskMenuText, ...text }
  // Renaming puts the cursor in the title's field: the menu closing doesn't take focus back to its button.
  const renaming = useRef(false)
  // Where its work goes, where that isn't the default branch: copied, as a branch's name is wanted elsewhere.
  const into =
    toward === undefined || toward === ''
      ? []
      : [
          <MenuItem key="into" icon="branch" description={t.intoAbout} onSelect={() => void copy(toward)}>
            {t.into} <code className={s.branch}>{toward}</code>
          </MenuItem>,
        ]
  // What moves it on where it stands, then what you do with it.
  const work = [
    onStartNow && (
      <MenuItem key="start" icon="play" onSelect={onStartNow}>
        {t.startNow}
      </MenuItem>
    ),
    onHold && (
      <MenuItem key="hold" icon="hold" onSelect={onHold}>
        {t.hold}
      </MenuItem>
    ),
    onChangeTeam && (
      <MenuItem key="team" icon="agents" onSelect={onChangeTeam}>
        {t.changeTeam}
      </MenuItem>
    ),
    onMakeChange && (
      <MenuItem key="make-change" icon="pr" description={t.makeChangeAbout} onSelect={onMakeChange}>
        {t.makeChange}
      </MenuItem>
    ),
    onMarkReady && (
      <MenuItem key="ready" icon="pr" onSelect={onMarkReady}>
        {t.markReady}
      </MenuItem>
    ),
    onResume && (
      <MenuItem key="resume" icon="arrow" onSelect={onResume}>
        {t.resume}
      </MenuItem>
    ),
    onReopen && (
      <MenuItem key="reopen" icon="corner" onSelect={onReopen}>
        {t.reopen}
      </MenuItem>
    ),
    onRename && (
      <MenuItem
        key="rename"
        icon="pencil"
        onSelect={() => {
          renaming.current = true
          onRename()
        }}
      >
        {t.rename}
      </MenuItem>
    ),
    onCopyLink && (
      <MenuItem key="copy-link" icon="copy" onSelect={onCopyLink}>
        {t.copyLink}
      </MenuItem>
    ),
    onOpen && editor !== undefined && (
      <MenuItem key="open" icon="external" onSelect={onOpen}>
        {t.open(editor)}
      </MenuItem>
    ),
    onAttach && (
      <MenuItem key="attach" icon="clip" onSelect={onAttach}>
        {t.attach}
      </MenuItem>
    ),
    shelf && (
      <MenuItem key="shelf" icon="move" onSelect={shelf.onMove}>
        {shelf.to === 'scratch' ? t.toScratch : t.toBoard}
      </MenuItem>
    ),
    onSavePreset && (
      <MenuItem key="preset" icon="list" onSelect={onSavePreset}>
        {t.savePreset}
      </MenuItem>
    ),
  ].filter(present)
  // Where it runs: another place moves it there.
  const place = runsOn
    ? [
        <MenuRadioGroup
          key="runs-on"
          label={t.runsOn}
          value={runsOn.value}
          onChange={(next) => {
            if (next !== runsOn.value) runsOn.onMove(next)
          }}
        >
          {runsOn.places.map((option) => (
            <MenuRadioItem
              key={option.value}
              value={option.value}
              // The home and its workers, marked as Runs on marks them on a plan.
              lead={<Icon name={option.value === 'home' ? 'house' : 'worker'} size={13} />}
              {...(option.hint === undefined ? {} : { hint: option.hint })}
              {...(option.value === runsOn.value || option.disabled === true ? {} : { description: t.runsOnAbout })}
              {...(option.disabled === true ? { disabled: true } : {})}
            >
              {option.label}
            </MenuRadioItem>
          ))}
        </MenuRadioGroup>,
      ]
    : []
  // Its own settings, changed in place.
  const settings = [
    conflicts && (
      <MenuSegments
        key="conflicts"
        label={t.conflicts}
        value={conflicts.choice}
        onChange={(choice) => conflicts.onChange(choice as TaskConflicts)}
        options={[
          { value: 'project', label: t.conflictsProject(conflicts.project) },
          { value: 'on', label: t.conflictsOn },
          { value: 'off', label: t.conflictsOff },
        ]}
      />
    ),
    allowEverything && (
      <MenuSwitchItem
        key="allow"
        checked={allowEverything.on}
        onCheckedChange={allowEverything.onChange}
        // Its project's switch holds over the task's: that one is turned off in the project's rules, which it opens.
        held={allowEverything.project}
        {...(onRules === undefined ? {} : { onHeld: onRules })}
        {...(allowEverything.project ? { note: t.allowAllHeld } : { description: t.allowAllAbout })}
      >
        {t.allowAll}
      </MenuSwitchItem>
    ),
  ].filter(present)
  // What stops or ends it, last; abandoning grey among the rest until pointed at.
  const end = [
    onStop && (
      <MenuItem key="stop" icon="hold" onSelect={onStop}>
        {t.stop}
      </MenuItem>
    ),
    onAbandon && (
      <MenuItem
        key="abandon"
        icon="close"
        tone="danger"
        quiet
        {...(merged ? { description: t.abandonMergedAbout } : {})}
        onSelect={onAbandon}
      >
        {t.abandon}
      </MenuItem>
    ),
  ].filter(present)
  const groups = [into, work, place, settings, end].filter((group) => group.length > 0)
  if (groups.length === 0) return null
  // Said on the button only where the task goes otherwise than its project.
  const differs = conflicts !== undefined && conflicts.choice !== 'project' && (conflicts.choice === 'on') !== conflicts.project
  return (
    <Menu
      label={t.label}
      align="end"
      width={280}
      descriptions="foot"
      returnFocus={() => {
        const back = !renaming.current
        renaming.current = false
        return back
      }}
      open={open}
      defaultOpen={defaultOpen}
      onOpenChange={onOpenChange}
      trigger={
        <ChromeButton icon="more" label={t.trigger} compact {...(differs ? { mark: t.conflictsHint(conflicts.choice === 'on') } : {})} />
      }
    >
      {groups.flatMap((group, at) => (at === 0 ? group : [<MenuSeparator key={`rule-${at}`} />, ...group]))}
    </Menu>
  )
}
