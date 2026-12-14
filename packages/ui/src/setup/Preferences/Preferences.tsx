import {
  type CSSProperties,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
  type Ref,
  useEffect,
  useId,
  useRef,
  useState,
} from 'react'

import { device } from '../../foundations/device'
import { Icon } from '../../foundations/Icon/Icon'
import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import { Button } from '../../primitives/Button/Button'
import { Choices } from '../../primitives/Choices/Choices'
import { Heading, type HeadingLevel } from '../../primitives/Heading/Heading'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import { Segmented } from '../../primitives/Segmented/Segmented'
import { Select } from '../../primitives/Select/Select'
import { Switch } from '../../primitives/Switch/Switch'
import { type AgentsWhy, fewerWords } from '../../chrome/LoadMeter/load'
import { EmptyState } from '../EmptyState/EmptyState'
import { useInSettingsPage } from '../SettingParts/inSettingsPage'
import { cutNote, SettingInfo } from '../SettingParts/SettingInfo'
import p from '../SettingParts/SettingParts.module.css'
import s from './Preferences.module.css'

/*
 * The app's own preferences, as sections that sit in any frame Settings
 * gives them: a module opened out in the Control Center, or a page of its
 * own. Each section is a short list of rows, a name and a line under it on
 * the left and the control at the end, ruled between; a row that only
 * matters while another is on sits in a well under it. Where a choice is
 * better seen than read, it is a picture: the editors by their own icons,
 * where Althar shows at the edge of the screen as the screen would look.
 * Each change goes out at once; the consumer keeps it.
 */

export type SettingListProps = RootProps<'div', { children: ReactNode }>

/** Rows of settings: on a settings page, on a white panel ruled between; elsewhere, ruled between in the frame it is given. */
export function SettingList({ children, className, ...rest }: SettingListProps) {
  const page = useInSettingsPage()
  return (
    <div className={cx(page ? p.rows : s.list, className)} {...rest}>
      {children}
    </div>
  )
}

export type SettingGroupProps = RootProps<
  'section',
  {
    title: string
    /** What the group is, beyond its name: on a settings page under its ⓘ, elsewhere a line under it. */
    note?: ReactNode
    /** What is done for the group as a whole, at the end of its heading: Add a folder. */
    action?: ReactNode
    /** The name's rank in the page's outline: one under the page's own. */
    headingLevel?: HeadingLevel
    children: ReactNode
  }
>

/** A part of a page of settings, by its name: its rows, or whatever it holds, under its heading. */
export function SettingGroup({ title, note, action, headingLevel = 2, children, className, ...rest }: SettingGroupProps) {
  const id = useId()
  const page = useInSettingsPage()
  if (page)
    return (
      <section aria-labelledby={id} className={cx(p.section, className)} {...rest}>
        <header className={p.sectionHead}>
          {/* The ⓘ beside the name, not in it: the section is named by its name alone. */}
          <span className={p.sectionName}>
            <Heading level={headingLevel} id={id} className={p.sectionTitle}>
              {title}
            </Heading>
            {note !== undefined && <SettingInfo text={{ label: `About ${title.toLowerCase()}` }}>{note}</SettingInfo>}
          </span>
          {action !== undefined && <div className={p.sectionAction}>{action}</div>}
        </header>
        <div className={p.sectionBody}>{children}</div>
      </section>
    )
  return (
    <section aria-labelledby={id} className={cx(s.group, className)} {...rest}>
      <div className={s.groupHead}>
        <div className={s.groupWords}>
          <Heading level={headingLevel} id={id} className={s.groupTitle}>
            {title}
          </Heading>
          {note !== undefined && <p className={s.groupNote}>{note}</p>}
        </div>
        {action !== undefined && <div className={s.groupAction}>{action}</div>}
      </div>
      {children}
    </section>
  )
}

export interface SettingRowProps {
  title: string
  /**
   * What it does, under the name. On a settings page, one short line at most: a first sentence that is short stays
   * under the name and the rest goes under its ⓘ (`cutNote`); a long one goes whole under the ⓘ.
   */
  note?: ReactNode
  /** What it does beyond its line, under its ⓘ, on a settings page. */
  more?: ReactNode
  /** A picture before the name, such as the round glyph of the switch it opened from. A settings page draws none. */
  glyph?: ReactNode
  /** A picture that has its own colours, such as a product's mark: before the name as it is, with no round glyph behind it. */
  mark?: ReactNode
  /** Set in under the row above, which it depends on. */
  indent?: boolean | undefined
  /** The control, at the end. It is named by `title` through the ids it is given. */
  children: (ids: { labelledBy: string; describedBy?: string }) => ReactNode
  /** Under the row, across it: what the row opens, such as a row that depends on it. */
  under?: ReactNode
  className?: string
  ref?: Ref<HTMLDivElement>
}

/** One setting: its name and line, and the control at the end. */
export function SettingRow({ title, note, more, glyph, mark, indent = false, children, under, className, ref }: SettingRowProps) {
  const id = useId()
  const page = useInSettingsPage()
  if (page) {
    const { line, more: rest } = cutNote(note)
    const tip = more ?? rest
    const shown = line !== null && line !== undefined && line !== ''
    const ids = { labelledBy: `${id}-t`, ...(shown ? { describedBy: `${id}-n` } : {}) }
    return (
      <div ref={ref} className={cx(p.row, className)} data-indent={indent || undefined}>
        <div className={p.rowWords}>
          <span className={p.rowName}>
            {mark !== undefined && (
              <span className={p.rowMark} aria-hidden="true">
                {mark}
              </span>
            )}
            <span id={ids.labelledBy}>{title}</span>
            {tip !== null && tip !== undefined && <SettingInfo text={{ label: `More about ${title.toLowerCase()}` }}>{tip}</SettingInfo>}
          </span>
          {shown && (
            <span id={ids.describedBy} className={p.rowLine}>
              {line}
            </span>
          )}
        </div>
        <div className={p.rowControl}>{children(ids)}</div>
        {under !== undefined && <div className={p.rowUnder}>{under}</div>}
      </div>
    )
  }
  const ids = { labelledBy: `${id}-t`, ...(note === undefined ? {} : { describedBy: `${id}-n` }) }
  const picture = glyph ?? mark
  return (
    <div ref={ref} className={cx(s.row, indent && s.indent, picture !== undefined && s.withGlyph, className)}>
      {picture !== undefined && (
        <span className={glyph === undefined ? s.asIs : s.glyph} aria-hidden="true">
          {picture}
        </span>
      )}
      <span className={s.words}>
        <span id={ids.labelledBy} className={s.title}>
          {title}
        </span>
        {note !== undefined && (
          <span id={ids.describedBy} className={s.note}>
            {note}
          </span>
        )}
      </span>
      <span className={s.control}>{children(ids)}</span>
      {under !== undefined && <div className={s.under}>{under}</div>}
    </div>
  )
}

export interface SettingSwitchProps {
  title: string
  note?: ReactNode
  /** What it does beyond its line, under its ⓘ, on a settings page. */
  more?: ReactNode
  glyph?: ReactNode
  /** A picture with its own colours before the name, in place of a glyph, as SettingRow takes one. */
  mark?: ReactNode
  checked: boolean
  onChange: (checked: boolean) => void
  disabled?: boolean | undefined
  indent?: boolean | undefined
  under?: ReactNode
}

/** A setting that is on or off, taking effect at once. */
export function SettingSwitch({ title, note, more, glyph, mark, checked, onChange, disabled, indent, under }: SettingSwitchProps) {
  return (
    <SettingRow title={title} note={note} more={more} glyph={glyph} mark={mark} indent={indent} under={under}>
      {(ids) => <Switch checked={checked} onChange={onChange} {...(disabled === undefined ? {} : { disabled })} {...ids} />}
    </SettingRow>
  )
}

/* ---- keep awake ------------------------------------------------------------------ */

export interface KeepAwakeText {
  title: string
  note: string
  battery: string
  /** On a settings page, on battery as a row of its own beside it: named whole, with what it costs. */
  batteryRow: string
  batteryNote: string
}

export const keepAwakeText: KeepAwakeText = {
  title: `Keep ${device.this} awake while work runs`,
  note: 'The display can still sleep.',
  battery: 'On battery too',
  batteryRow: 'Stay awake on battery',
  batteryNote: 'Drains the battery faster.',
}

export interface KeepAwakeProps {
  on: boolean
  onChange: (on: boolean) => void
  /** Whether it holds on battery as well as plugged in. */
  onBattery: boolean
  onBatteryChange: (on: boolean) => void
  text?: Partial<KeepAwakeText>
}

/** Whether Althar keeps the Mac from sleeping while work runs, and, in a well under it, whether on battery as well. */
export function KeepAwake({ on, onChange, onBattery, onBatteryChange, text }: KeepAwakeProps) {
  const t = { ...keepAwakeText, ...text }
  const page = useInSettingsPage()
  // On a settings page, on battery is a row of its own under it, named whole so it reads without the one above; it waits on it.
  if (page)
    return (
      <>
        <SettingSwitch title={t.title} note={t.note} checked={on} onChange={onChange} />
        <SettingSwitch title={t.batteryRow} note={t.batteryNote} checked={onBattery} onChange={onBatteryChange} disabled={!on} />
      </>
    )
  return (
    <SettingSwitch
      title={t.title}
      note={t.note}
      glyph={<Icon name="cup" size={15} />}
      checked={on}
      onChange={onChange}
      under={
        <div className={cx(s.well, !on && s.wellOff)}>
          <SettingSwitch title={t.battery} checked={onBattery} onChange={onBatteryChange} disabled={!on} />
        </div>
      }
    />
  )
}

/* ---- agents at once ------------------------------------------------------------- */

/** The machine the default comes from: how many it runs at once by default, its memory in GB and its cores. */
export interface AtOnceMachine {
  readonly count: number
  readonly memory: number
  readonly cores: number
}

export interface AgentsAtOnceText {
  title: string
  /** What the number means as it moves: at the default, what it comes from; past it, what that does to this Mac. */
  note: (count: number, machine: AtOnceMachine) => string
  /** Compact, one plain line whatever the number. */
  short: string
  /** Fewer may work for now than the number says, and until when: said at the number, in its note's place. */
  fewer: (atOnce: number, why: AgentsWhy) => string
  /** The default's mark on the scale. */
  mark: (machine: AtOnceMachine) => string
  /** The number as a screen reader says it: the default's, said to be. */
  value: (count: number, machine: AtOnceMachine) => string
  /** Goes back to the default. */
  reset: string
}

export const agentsAtOnceText: AgentsAtOnceText = {
  title: 'Agents at once',
  note: (n, { count, memory, cores }) => {
    if (n === count) return `Default for ${memory} GB and ${cores} cores`
    if (n <= count) return 'Below the default'
    if (n <= count + 2) return 'Tests may slow down'
    return 'May run hot'
  },
  short: 'The rest wait their turn',
  fewer: fewerWords,
  mark: ({ count }) => `${count} · ${device.this}`,
  value: (n, { count }) => (n === count ? `${n}, ${device.this}’s default` : String(n)),
  reset: 'Use the default',
}

export interface AgentsAtOnceProps {
  /** How many tasks' agents work at once now: the person's number, else the default. */
  count: number
  /** Whether the person's own number is kept, as it may be the default's number too. Without it, a number other than the default is. */
  own?: boolean
  /** The default, and the machine it comes from. */
  machine: AtOnceMachine
  /** The most the person can choose. */
  most?: number
  /** A number of their own; null goes back to the default, as does the default's own number. */
  onChange: (count: number | null) => void
  /** Fewer may work for now than the number says, while this computer is under load, and why: the note says so at the number. */
  fewer?: { readonly atOnce: number; readonly why: AgentsWhy } | null
  /**
   * Alone on a sheet of its own, as the quick settings have it: one plain
   * line under its name, a step on the track for each number, and no scale
   * under it, the default only its mark. The sheet's padding is its own.
   */
  compact?: boolean
  /** Shown as it stands, unchangeable: where the machine it's about doesn't take a change from here. Nothing moves or sends. */
  disabled?: boolean
  text?: Partial<AgentsAtOnceText>
}

/**
 * How many tasks' agents work at once on this machine, and why: a stepped
 * track from one to the most, the default from its memory and cores marked
 * on it. The thumb clicks into the default as it passes; past it the track,
 * the number and the row's glyph warm, and the glyph breathes faster, the
 * further it goes. A drag goes out once it is let go. Of what runs now it
 * says only that fewer may work for a while, and why, while that is so: the
 * number stays the person's, and Settings stays calm.
 */
export function AgentsAtOnce({
  count,
  own: kept,
  machine,
  most = 16,
  onChange,
  fewer,
  compact = false,
  disabled = false,
  text,
}: AgentsAtOnceProps) {
  const t = { ...agentsAtOnceText, ...text }
  // While the thumb is held, the number it is on; it goes out once let go.
  const [held, setHeld] = useState<number | null>(null)
  const [clicks, setClicks] = useState(0)
  const track = useRef<HTMLDivElement>(null)
  const n = held ?? count
  const own = held === null ? (kept ?? n !== machine.count) : n !== machine.count
  const heat = Math.max(0, Math.min(1, (n - machine.count) / Math.max(1, most - machine.count)))
  // At the number, not while the thumb is held: fewer for now, where it is fewer than this number.
  const now = fewer != null && held === null && fewer.atOnce < count ? t.fewer(fewer.atOnce, fewer.why) : null
  const at = (v: number) => `${((v - 1) / Math.max(1, most - 1)) * 100}%`
  const clamp = (v: number) => Math.max(1, Math.min(most, v))
  const show = (next: number) => {
    if (next === machine.count && n !== machine.count) setClicks((c) => c + 1)
  }
  const send = (next: number) => {
    if (next !== count || (next === machine.count && kept === true)) onChange(next === machine.count ? null : next)
  }
  const from = (x: number) => {
    const box = track.current?.getBoundingClientRect()
    if (box === undefined || box.width === 0) return n
    const raw = 1 + ((x - box.left) / box.width) * (most - 1)
    // The default pulls the thumb in as it passes.
    if (Math.abs(raw - machine.count) < 0.6) return machine.count
    return clamp(Math.round(raw))
  }
  const hold = (next: number) => {
    show(next)
    setHeld(next)
  }
  const heatStyle = { '--heat': heat } as CSSProperties
  return (
    <SettingRow
      title={t.title}
      {...(compact ? { className: s.compact } : {})}
      note={
        <>
          {now ?? (compact ? t.short : t.note(n, machine))}
          {own && held === null && !disabled && (
            <>
              {' '}
              <LinkButton
                className={s.reset}
                onClick={() => {
                  show(machine.count)
                  onChange(null)
                }}
              >
                {t.reset}
              </LinkButton>
            </>
          )}
        </>
      }
      glyph={
        <span className={s.breathe} style={{ ...heatStyle, '--speed': `${2.8 - heat * 2.1}s` } as CSSProperties}>
          <Icon name="agents" size={15} />
        </span>
      }
      under={
        <div className={s.slider} style={heatStyle}>
          <div
            ref={track}
            className={s.track}
            role="slider"
            // Unchangeable, it takes no focus, press or key: it says what it is, and that it can't be changed.
            {...(disabled ? { 'aria-disabled': true, 'data-disabled': '' } : { tabIndex: 0 })}
            aria-label={t.title}
            aria-valuemin={1}
            aria-valuemax={most}
            aria-valuenow={n}
            aria-valuetext={t.value(n, machine)}
            onPointerDown={(e: PointerEvent<HTMLDivElement>) => {
              if (disabled) return
              e.currentTarget.setPointerCapture?.(e.pointerId)
              hold(from(e.clientX))
            }}
            onPointerMove={(e: PointerEvent<HTMLDivElement>) => {
              if (held !== null) hold(from(e.clientX))
            }}
            onPointerUp={() => {
              if (held === null) return
              setHeld(null)
              send(held)
            }}
            onPointerCancel={() => setHeld(null)}
            onKeyDown={(e: KeyboardEvent<HTMLDivElement>) => {
              if (disabled) return
              const steps: Record<string, number> = {
                ArrowRight: n + 1,
                ArrowUp: n + 1,
                ArrowLeft: n - 1,
                ArrowDown: n - 1,
                Home: 1,
                End: most,
              }
              const next = steps[e.key]
              if (next === undefined) return
              e.preventDefault()
              show(clamp(next))
              send(clamp(next))
            }}
          >
            <div className={s.rail}>
              <div className={s.fill} style={{ width: at(n) }} />
            </div>
            {compact && (
              <span className={s.steps} aria-hidden="true">
                {Array.from({ length: most }, (_, i) => i + 1).map((step) => (
                  <i key={step} className={cx(s.step, step <= n && s.stepIn)} style={{ left: at(step) }} />
                ))}
              </span>
            )}
            <span className={s.atDefault} style={{ left: at(machine.count) }} />
            <span key={clicks} className={cx(s.thumb, held !== null && s.held, !own && clicks > 0 && s.clicked)} style={{ left: at(n) }} />
          </div>
          {!compact && (
            <div className={s.scale} aria-hidden="true">
              {/* The default at an end of the scale stands for that end's number. */}
              <span>{machine.count === 1 ? '' : 1}</span>
              <span
                className={cx(s.mark, machine.count === 1 && s.markStart, machine.count === most && s.markEnd)}
                style={{ left: at(machine.count) }}
              >
                {t.mark(machine)}
              </span>
              <span>{machine.count === most ? '' : most}</span>
            </div>
          )}
        </div>
      }
    >
      {() => (
        <span className={s.value} style={heatStyle} aria-hidden="true">
          {n}
        </span>
      )}
    </SettingRow>
  )
}

/* ---- open files in --------------------------------------------------------------- */

export interface OpenFilesInText {
  title: string
  /** What the choice is for, under the section's ⓘ. */
  note: string
  /** With no editor found: what will be here, and how one gets here. */
  none: string
  noneLine: string
  /** Looks for editors again, once one is installed. */
  lookAgain: string
}

export const openFilesInText: OpenFilesInText = {
  title: 'Open files in',
  note: 'A task’s files and its folder open in this editor, from its changes, its conversation and its menu.',
  none: 'No editor found',
  noneLine: `Install an editor such as VS Code, Cursor or Zed, and it shows here. Until then, files open in ${device.files}.`,
  lookAgain: 'Look again',
}

export interface EditorOption<V extends string> {
  value: V
  label: string
  /** Its own icon, as its app has it. Without one, its first letter. */
  picture?: ReactNode
}

export interface OpenFilesInProps<V extends string> {
  /** The editors there are to open in. */
  editors: readonly EditorOption<V>[]
  value: V | null
  onChange: (editor: V) => void
  /** Looks for editors again; offered only with none found. Without it, nothing to press. */
  onLookAgain?: () => void
  /** Looking for them again is under way. */
  looking?: boolean
  /** The rank of the section's name; the heading that says none was found is one under it. */
  headingLevel?: HeadingLevel
  text?: Partial<OpenFilesInText>
}

/**
 * Which editor a task's files and folder open in: a section, each editor by its own icon on its panel; with none found,
 * what will be here and how one gets here.
 */
export function OpenFilesIn<V extends string>({
  editors,
  value,
  onChange,
  onLookAgain,
  looking = false,
  headingLevel = 2,
  text,
}: OpenFilesInProps<V>) {
  const t = { ...openFilesInText, ...text }
  return (
    <SettingGroup title={t.title} note={t.note} headingLevel={headingLevel}>
      {editors.length === 0 ? (
        <EmptyState
          icon="file"
          title={t.none}
          line={t.noneLine}
          headingLevel={Math.min(headingLevel + 1, 6) as HeadingLevel}
          {...(onLookAgain === undefined
            ? {}
            : {
                actions: (
                  <Button size="small" icon="reload" busy={looking} onClick={onLookAgain}>
                    {t.lookAgain}
                  </Button>
                ),
              })}
        />
      ) : (
        <SettingList className={s.editorsPanel}>
          <Choices
            label={t.title}
            layout="tiles"
            className={s.editors}
            options={editors.map((editor) => ({
              value: editor.value,
              title: editor.label,
              picture: editor.picture ?? <span className={s.letter}>{editor.label.slice(0, 1)}</span>,
            }))}
            value={value}
            onChange={onChange}
          />
        </SettingList>
      )}
    </SettingGroup>
  )
}

/* ---- dictation -------------------------------------------------------------------- */

export interface DictationSettingsText {
  microphone: string
  microphoneNote: string
  systemDefault: string
  permission: string
  allowed: string
  denied: string
  /** Where the system asks the first time (macOS). */
  ask: string
  /** Where Althar can't tell (Linux). */
  unknown: string
  openSettings: string
  /** The word at the row's end, for each. */
  states: Record<DictationPermission, string>
  model: string
  remove: string
  /** Under Remove, once the model is here. */
  removeNote: string
  /** Where the model isn't on the computer: what dictating does. */
  absent: (name: string, size: string) => string
  present: (name: string, onDisk: string) => string
  /** A download that stopped part-way left some of it on disk. */
  partial: (name: string, onDisk: string, size: string) => string
  downloading: (name: string, got: string, size: string) => string
}

export const dictationSettingsText: DictationSettingsText = {
  microphone: 'Microphone',
  microphoneNote: 'Which input dictation listens to.',
  systemDefault: 'System default',
  permission: 'Permission',
  allowed: 'Dictation is allowed to use the microphone.',
  denied: 'The microphone is turned off for Althar, so dictation can’t hear you.',
  ask: 'The system asks the first time you dictate.',
  unknown: 'Althar can’t check this on your system. Dictation tells you if the microphone can’t be used.',
  openSettings: 'Open System Settings',
  states: { allowed: 'Allowed', denied: 'Not allowed', ask: 'Not asked yet', unknown: 'Not checked' },
  model: 'Speech model',
  remove: 'Remove',
  removeNote: 'Removing it frees the space. The next time you dictate, Althar downloads it again.',
  absent: (name, size) => `${name} isn’t on this computer. Dictating downloads it first (${size}).`,
  present: (name, onDisk) => `${name}, ${onDisk} on disk.`,
  partial: (name, onDisk, size) => `${name} is only partly here: ${onDisk} of ${size} on disk.`,
  downloading: (name, got, size) => `Downloading ${name}: ${got} of ${size}.`,
}

export type DictationPermission = 'allowed' | 'denied' | 'ask' | 'unknown'

export interface DictationSettingsProps {
  /** The inputs the system names; none until it lets Althar hear one. */
  microphones: readonly { id: string; label: string }[]
  /** The chosen input's id, or null for the system's default. */
  microphone: string | null
  onMicrophone: (id: string | null) => void
  permission: DictationPermission
  /** Opens the system's microphone settings; absent where there are none to open. */
  onOpenSettings?: () => void
  model: {
    name: string
    state: 'present' | 'partial' | 'absent' | 'downloading'
    /** What it takes on disk, as words: 670 MB. */
    onDisk: string
    /** What the whole model is, as words. */
    size: string
    /** What has come down so far, as words, while it downloads. */
    got?: string
  }
  onRemove: () => void
  /** Removing is under way. */
  removing?: boolean
  text?: Partial<DictationSettingsText>
}

const DEFAULT_INPUT = 'default'

/** Dictation's settings: the microphone it hears, whether the system lets it, and the speech model on disk, with Remove to free it. */
export function DictationSettings({
  microphones,
  microphone,
  onMicrophone,
  permission,
  onOpenSettings,
  model,
  onRemove,
  removing = false,
  text,
}: DictationSettingsProps) {
  const t = { ...dictationSettingsText, ...text }
  const there = microphone !== null && microphones.some((m) => m.id === microphone)
  const modelNote =
    model.state === 'present'
      ? t.present(model.name, model.onDisk)
      : model.state === 'partial'
        ? t.partial(model.name, model.onDisk, model.size)
        : model.state === 'downloading'
          ? t.downloading(model.name, model.got ?? model.onDisk, model.size)
          : t.absent(model.name, model.size)
  return (
    <SettingList>
      <SettingRow title={t.microphone} note={t.microphoneNote} glyph={<Icon name="mic" size={15} />}>
        {() => (
          <Select
            variant="filled"
            width={200}
            label={t.microphone}
            options={[{ value: DEFAULT_INPUT, label: t.systemDefault }, ...microphones.map((m) => ({ value: m.id, label: m.label }))]}
            value={there ? microphone : DEFAULT_INPUT}
            onChange={(id) => onMicrophone(id === DEFAULT_INPUT ? null : id)}
          />
        )}
      </SettingRow>
      <SettingRow
        title={t.permission}
        note={
          <>
            {permission === 'allowed' ? t.allowed : permission === 'denied' ? t.denied : permission === 'ask' ? t.ask : t.unknown}
            {permission === 'denied' && onOpenSettings !== undefined && (
              <>
                {' '}
                <LinkButton onClick={onOpenSettings}>{t.openSettings}</LinkButton>
              </>
            )}
          </>
        }
      >
        {() => (
          <span className={s.state} data-state={permission}>
            {t.states[permission]}
          </span>
        )}
      </SettingRow>
      <SettingRow
        title={t.model}
        note={model.state === 'present' || model.state === 'partial' ? `${modelNote} ${t.removeNote}` : modelNote}
      >
        {() =>
          model.state === 'present' || model.state === 'partial' ? (
            <Button size="small" variant="danger" busy={removing} onClick={onRemove}>
              {t.remove}
            </Button>
          ) : null
        }
      </SettingRow>
    </SettingList>
  )
}

/* ---- notifications --------------------------------------------------------------- */

/** What Althar tells the person about outside its window, each on or off. */
export interface NotifyChoices {
  /** A call waits on them: a permission, a plan, a question. */
  readonly calls: boolean
  /** A task is ready for them to look at. */
  readonly ready: boolean
  /** Work stopped and couldn't start again. */
  readonly stopped: boolean
  /** How many wait, on the Dock icon. */
  readonly badge: boolean
}

export interface NotificationSettingsText {
  calls: string
  callsNote: string
  ready: string
  stopped: string
  badge: string
}

export const notificationSettingsText: NotificationSettingsText = {
  calls: 'A call waits on you',
  callsNote: 'A permission, a plan to look at, a question.',
  ready: 'A task is ready for you',
  stopped: 'Work stopped and couldn’t start again',
  badge: 'Count them on the Dock icon',
}

export interface NotificationSettingsProps {
  value: NotifyChoices
  onChange: (key: keyof NotifyChoices, on: boolean) => void
  /** Whether the system can carry a count on the app's icon; without one (Windows), no such row. */
  count?: boolean
  text?: Partial<NotificationSettingsText>
}

/** What comes as a notification, and whether the Dock counts it. */
export function NotificationSettings({ value, onChange, count = true, text }: NotificationSettingsProps) {
  const t = { ...notificationSettingsText, ...text }
  const row = (key: keyof NotifyChoices, title: string, note?: string) => (
    <SettingSwitch key={key} title={title} note={note} checked={value[key]} onChange={(on) => onChange(key, on)} />
  )
  return (
    <>
      {row('calls', t.calls, t.callsNote)}
      {row('ready', t.ready)}
      {row('stopped', t.stopped)}
      {count && row('badge', t.badge)}
    </>
  )
}

export interface NotificationSoundText {
  title: string
  note?: string
  none: string
  /** The system's own sound, where there are no named ones to choose from. */
  system: string
  play: (sound: string) => string
}

export const notificationSoundText: NotificationSoundText = {
  title: 'Sound',
  none: 'None',
  system: 'The system’s sound',
  play: (sound) => `Play ${sound}`,
}

export interface NotificationSoundProps {
  /** The sounds there are, by name. */
  sounds: readonly string[]
  /** The one chosen; null for none. */
  value: string | null
  onChange: (sound: string | null) => void
  /** Plays a sound once. Choosing one plays it too, so the person hears what they chose. */
  onPlay?: (sound: string) => void
  /** Offer the system's own sound, as `system`'s value, for a system without named ones (Windows, Linux). */
  system?: string
  text?: Partial<NotificationSoundText>
}

const NONE = '__none'

/** Which sound a notification plays, heard as it is chosen, or none. */
export function NotificationSound({ sounds, value, onChange, onPlay, system, text }: NotificationSoundProps) {
  const t = { ...notificationSoundText, ...text }
  const named = (sound: string) => (sound === system ? t.system : sound)
  return (
    <SettingRow title={t.title} note={t.note} glyph={<Icon name="sound" size={15} />}>
      {() => (
        <span className={s.sound}>
          {onPlay && value !== null && <IconButton icon="play" label={t.play(named(value))} size="small" onClick={() => onPlay(value)} />}
          <Select
            label={t.title}
            options={[
              { value: NONE, label: t.none },
              ...(system === undefined ? [] : [{ value: system, label: t.system }]),
              ...sounds.map((sound) => ({ value: sound, label: sound })),
            ]}
            value={value ?? NONE}
            onChange={(next) => {
              const sound = next === NONE ? null : next
              onChange(sound)
              if (sound !== null) onPlay?.(sound)
            }}
            width={system === undefined ? 132 : 168}
          />
        </span>
      )}
    </SettingRow>
  )
}

/* ---- usage data ------------------------------------------------------------------ */

export interface UsageDataText {
  title: string
  note: string
  /** Why it is off, whatever was chosen. */
  doNotTrack: string
}

export const usageDataText: UsageDataText = {
  title: 'Usage data',
  note: 'Anonymous. Never your code or any name.',
  doNotTrack: 'Off while DO_NOT_TRACK is set.',
}

export interface UsageDataProps {
  on: boolean
  onChange: (on: boolean) => void
  /** DO_NOT_TRACK is set where Althar started: off, whatever was chosen, and not turned on here. */
  doNotTrack?: boolean
  text?: Partial<UsageDataText>
}

/** Whether Althar sends anonymous usage data, with the one line on what it sends. */
export function UsageData({ on, onChange, doNotTrack = false, text }: UsageDataProps) {
  const t = { ...usageDataText, ...text }
  return (
    <SettingSwitch
      title={t.title}
      note={doNotTrack ? t.doNotTrack : t.note}
      checked={on && !doNotTrack}
      onChange={onChange}
      disabled={doNotTrack}
    />
  )
}

/* ---- crash reports ----------------------------------------------------------------- */

export interface CrashReportsText {
  title: string
  note: string
  /** Why it is off, whatever was chosen. */
  doNotTrack: string
}

export const crashReportsText: CrashReportsText = {
  title: 'Crash reports',
  note: 'What failed, and where. Never your code or any name.',
  doNotTrack: 'Off while DO_NOT_TRACK is set.',
}

export interface CrashReportsProps {
  on: boolean
  onChange: (on: boolean) => void
  /** DO_NOT_TRACK is set where Althar started: off, whatever was chosen, and not turned on here. */
  doNotTrack?: boolean
  text?: Partial<CrashReportsText>
}

/** Whether Althar sends crash reports, with the one line on what they carry and never carry; beside usage data, a switch of its own. */
export function CrashReports({ on, onChange, doNotTrack = false, text }: CrashReportsProps) {
  const t = { ...crashReportsText, ...text }
  return (
    <SettingSwitch
      title={t.title}
      note={doNotTrack ? t.doNotTrack : t.note}
      checked={on && !doNotTrack}
      onChange={onChange}
      disabled={doNotTrack}
    />
  )
}

export interface CrashReportsLineText {
  title: string
  note: string
  doNotTrack: string
}

export const crashReportsLineText: CrashReportsLineText = {
  title: 'Crash reports',
  note: 'go to Althar’s team. Never your code or any name.',
  doNotTrack: 'are off while DO_NOT_TRACK is set.',
}

export interface CrashReportsLineProps extends CrashReportsProps {
  text?: Partial<CrashReportsLineText>
  className?: string
}

/**
 * Crash reports, asked once, as one quiet line with its switch at the end,
 * for a first screen to carry at its foot: not a dialog, and nothing to
 * answer before going on. Settings has the same switch.
 */
export function CrashReportsLine({ on, onChange, doNotTrack = false, text, className }: CrashReportsLineProps) {
  const t = { ...crashReportsLineText, ...text }
  const id = useId()
  return (
    <p className={cx(s.line, className)}>
      <span className={s.lineWords}>
        <span id={`${id}-t`} className={s.lineTitle}>
          {t.title}
        </span>{' '}
        <span id={`${id}-n`}>{doNotTrack ? t.doNotTrack : t.note}</span>
      </span>
      <Switch checked={on && !doNotTrack} onChange={onChange} disabled={doNotTrack} labelledBy={`${id}-t`} describedBy={`${id}-n`} />
    </p>
  )
}

/* ---- where Althar shows in another app ------------------------------------------- */

export interface EdgeSceneProps {
  /** A notch in the middle of the menu bar, for the island to go round. */
  notch?: boolean
  /** At the top: the island round the notch, in the middle. */
  top?: ReactNode
  /** In the menu bar, at its end beside the clock: Althar's mark. */
  menuItem?: ReactNode
  /** What opens from it, hung under the top in the middle, or under the menu item at the end. */
  sheet?: ReactNode
  /** The clock in the menu bar. */
  time?: string
  /** How wide the slice of screen is drawn, before it is scaled to fit. */
  width?: number
  height?: number
  className?: string
}

/**
 * A slice of the top of a Mac's screen, the wallpaper in Althar's light and
 * the menu bar across it, drawn at its own size and scaled to whatever
 * holds it: a picture of what Althar would put there. The consumer gives
 * what goes in it, the real island or mark and its sheet; nothing in it can
 * be pressed.
 */
export function EdgeScene({ notch = false, top, menuItem, sheet, time = '14:32', width = 560, height = 300, className }: EdgeSceneProps) {
  const frame = useRef<HTMLDivElement>(null)
  const [scale, setScale] = useState(0.6)
  useEffect(() => {
    const el = frame.current
    if (el === null || typeof ResizeObserver === 'undefined') return
    const measure = () => setScale(el.clientWidth / width)
    measure()
    const observer = new ResizeObserver(measure)
    observer.observe(el)
    return () => observer.disconnect()
  }, [width])
  return (
    <div ref={frame} className={cx(s.scene, className)} style={{ aspectRatio: `${width} / ${height}` } as CSSProperties} aria-hidden="true">
      <div className={s.stage} style={{ width, height, transform: `scale(${scale})` }} inert>
        <div className={s.menuBar}>
          <span className={s.apple} />
          <span className={s.menuWords}>
            <b>Xcode</b> File Edit View
          </span>
          {notch && <span className={s.notch} />}
          <span className={s.menuEnd}>
            {menuItem !== undefined && <span className={s.menuItem}>{menuItem}</span>}
            <span>{time}</span>
          </span>
        </div>
        {top !== undefined && <div className={s.top}>{top}</div>}
        {sheet !== undefined && <div className={cx(s.hung, menuItem !== undefined ? s.hungEnd : s.hungMiddle)}>{sheet}</div>}
      </div>
    </div>
  )
}

export interface EdgePlaceOption<V extends string> {
  value: V
  title: string
  note?: string
  /** What the screen would look like: an EdgeScene. */
  picture: ReactNode
}

export interface EdgePlacesProps<V extends string> {
  /** What is being chosen. */
  label: string
  options: readonly EdgePlaceOption<V>[]
  value: V | null
  onChange: (value: V) => void
  className?: string
}

/**
 * Where Althar shows while you are in another app, each place as the screen
 * would look with it there. Each is a radio named by its words; pressing
 * anywhere on its card chooses it, and arrows move between them, as the
 * browser's own radios do. The picture sits beside the radio, not inside it,
 * since what it draws may hold buttons of its own.
 */
export function EdgePlaces<V extends string>({ label, options, value, onChange, className }: EdgePlacesProps<V>) {
  const name = useId()
  return (
    <div role="radiogroup" aria-label={label} className={cx(s.places, className)}>
      {options.map((option) => (
        <div key={option.value} className={s.place}>
          {option.picture}
          <label className={s.placeWords}>
            <input
              type="radio"
              name={name}
              value={option.value}
              checked={option.value === value}
              onChange={() => onChange(option.value)}
              className={s.input}
            />
            <span className={s.placeTitle}>
              <span className={s.radio} aria-hidden="true" />
              {option.title}
            </span>
            {option.note !== undefined && <span className={s.placeNote}>{option.note}</span>}
          </label>
        </div>
      ))}
    </div>
  )
}

export interface EdgeHereProps {
  /** Where it shows: In the system tray. */
  title: string
  /** How to reach what it shows. */
  note?: string
  /** Why it is there and not elsewhere, or what the system may do with it. */
  why?: string
  /** What the screen looks like with it there: an EdgeScene, or an EdgeMini, larger. */
  picture: ReactNode
  className?: string
}

/** Where Althar shows on a system that leaves nothing to choose: as the screen looks with it there, and where that is, in words. */
export function EdgeHere({ title, note, why, picture, className }: EdgeHereProps) {
  return (
    <div className={cx(s.here, className)}>
      <div className={s.herePicture}>{picture}</div>
      <div className={s.hereWords}>
        <span className={s.hereTitle}>{title}</span>
        {note !== undefined && <span className={s.hereNote}>{note}</span>}
        {why !== undefined && <span className={s.hereWhy}>{why}</span>}
      </div>
    </div>
  )
}

/* ---- browser --------------------------------------------------------------------- */

/** Where a link in a thread opens: beside the conversation for a local address and in the person's browser for the web, always beside, or always in their browser. */
export type LinksOpen = 'local' | 'beside' | 'outside'

/** How long pages keep cookies: until the page closes, until Althar quits, until the task is done, or as long as each site asks. */
export type CookieKeep = 'page' | 'quit' | 'task' | 'site'

export interface BrowserPreferencesText {
  links: string
  linksNote: string
  linksNoteBeside: string
  linksNoteOutside: string
  local: string
  beside: string
  outside: string
  keep: string
  keepNote: string
  keeps: Readonly<Record<CookieKeep, string>>
  stored: string
  storedNote: string
  cleared: string
  clear: string
}

export const browserPreferencesText: BrowserPreferencesText = {
  links: 'Links from threads',
  linksNote:
    'What runs on this computer opens beside; the web, where you’re signed in, opens in your browser. A task’s run always opens beside.',
  linksNoteBeside: 'Every link opens beside the conversation, the web too. A task’s run always opens beside.',
  linksNoteOutside: 'Every link opens in your browser. A task’s run still opens beside its conversation.',
  local: 'Local only',
  beside: 'All beside',
  outside: 'All in your browser',
  keep: 'Keep cookies',
  keepNote: 'Each task’s pages keep their own, apart from your browser’s and other tasks’.',
  keeps: {
    page: 'Until the page closes',
    quit: 'Until Althar quits',
    task: 'Until the task is done',
    site: 'As long as each site asks',
  },
  stored: 'Cookies and storage',
  storedNote: 'What every page beside a conversation has kept.',
  cleared: 'None kept.',
  clear: 'Clear all',
}

export interface BrowserPreferencesProps {
  links: LinksOpen
  onLinks: (links: LinksOpen) => void
  keep: CookieKeep
  onKeep: (keep: CookieKeep) => void
  /** Clears every page's cookies and storage. */
  onClear: () => void
  /** Clearing is under way. */
  clearing?: boolean
  /** Cleared, since this section opened. */
  cleared?: boolean
  text?: Partial<BrowserPreferencesText>
}

/** The pages beside conversations: where a thread's links open, how long pages keep cookies, and clearing what they kept. */
export function BrowserPreferences({
  links,
  onLinks,
  keep,
  onKeep,
  onClear,
  clearing = false,
  cleared = false,
  text,
}: BrowserPreferencesProps) {
  const t = { ...browserPreferencesText, ...text }
  const keeps: ReadonlyArray<CookieKeep> = ['page', 'quit', 'task', 'site']
  return (
    <SettingList>
      <SettingRow
        title={t.links}
        note={links === 'beside' ? t.linksNoteBeside : links === 'outside' ? t.linksNoteOutside : t.linksNote}
        glyph={<Icon name="globe" size={15} />}
      >
        {() => (
          <Segmented<LinksOpen>
            label={t.links}
            value={links}
            onChange={onLinks}
            options={[
              { value: 'local', label: t.local },
              { value: 'beside', label: t.beside },
              { value: 'outside', label: t.outside },
            ]}
          />
        )}
      </SettingRow>
      <SettingRow title={t.keep} note={t.keepNote} glyph={<Icon name="cookie" size={15} />}>
        {() => (
          <Select<CookieKeep>
            label={t.keep}
            width={230}
            options={keeps.map((value) => ({ value, label: t.keeps[value] }))}
            value={keep}
            onChange={onKeep}
          />
        )}
      </SettingRow>
      <SettingRow title={t.stored} note={cleared ? t.cleared : t.storedNote} glyph={<Icon name="remove" size={15} />}>
        {() => (
          <Button size="small" busy={clearing} onClick={onClear}>
            {t.clear}
          </Button>
        )}
      </SettingRow>
    </SettingList>
  )
}
