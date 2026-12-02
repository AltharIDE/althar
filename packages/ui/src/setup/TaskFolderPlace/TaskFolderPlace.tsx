import { device } from '../../foundations/device'
import { Icon } from '../../foundations/Icon/Icon'
import { Menu, MenuItem, MenuRadioGroup, MenuRadioItem, MenuSeparator } from '../../primitives/Menu/Menu'
import { Problem } from '../../primitives/Problem/Problem'
import { SettingRow } from '../Preferences/Preferences'
import s from './TaskFolderPlace.module.css'

/*
 * Where new tasks' folders go, as one row of Work on this computer (DEV-145).
 * At its end, quiet till the pointer comes, the place as a file manager says
 * it, the folder above then its own (Studio SSD › Althar, Home › Althar,
 * D: › Althar), opening a menu: the folder chosen and the default, another
 * folder from the system's picker, and the folder shown in the file manager.
 * Its full path is on hover and in the menu. Under the name, one line of
 * facts: trouble first, a warm dot and a few words with what happens
 * meanwhile, whose fix leads the menu; then the disk's free space, folders
 * left in earlier places, and who set it where it's set outside. A picked
 * folder Althar won't use is said in red under the row, and goes with the
 * next try.
 */

export interface TaskFolderPlaceText {
  title: string
  free: (size: string) => string
  /** Little room left: new tasks' folders may not fit. */
  low: (size: string) => string
  missing: (inUse: string) => string
  unwritable: (inUse: string) => string
  earlier: (count: number, folder: string) => string
  environment: string
  sandboxed: string
  menu: string
  goIn: string
  default: string
  useInstead: (folder: string) => string
  choose: string
  show: string
}

/** Bytes as GB, or TB from a thousand: 612 GB, 1.2 GB, 2.1 TB. */
const sizeOf = (bytes: number): string => {
  const gb = bytes / 1024 ** 3
  if (gb >= 1000) return `${(gb / 1024).toFixed(1)} TB`
  return `${gb < 10 ? gb.toFixed(1) : Math.round(gb)} GB`
}

export const taskFolderPlaceText: TaskFolderPlaceText = {
  title: 'Task folders',
  free: (size) => `${size} free`,
  low: (size) => `${size} left`,
  missing: (inUse) => `Not connected · new tasks use ${inUse}`,
  unwritable: (inUse) => `Can’t be written to · new tasks use ${inUse}`,
  earlier: (count, folder) => (count === 1 ? `1 earlier folder still in ${folder}` : `${count} earlier folders still in ${folder}`),
  environment: 'Set by ALTHAR_WORKTREES',
  sandboxed: 'Kept beside Althar’s data in the Flatpak',
  menu: 'Where task folders go',
  goIn: 'New tasks’ folders go in',
  default: 'Default',
  useInstead: (folder) => `Use ${folder} instead`,
  choose: 'Choose another folder…',
  show: `Show in ${device.files}`,
}

/** Under this much free space a task's folder may not fit: a fresh worktree and its setup's installs take a few GB. */
export const TASK_FOLDERS_LOW = 5 * 1024 ** 3

export interface TaskFolderPlaceProps {
  /** The folder above, then its own name: what the control says. */
  crumbs: readonly [string, string]
  /** The folder's full path, as the person knows the place. */
  path: string
  /** Where the platform keeps them, the same way. */
  defaultPath: string
  /** Where new tasks' folders go now: the default while the chosen one can't be used. */
  inUse: string
  /** Who set it: the person or the platform, which the menu changes; set outside, it only says so. */
  from: 'setting' | 'default' | 'environment' | 'sandboxed'
  /** Why the chosen folder can't be used now. */
  problem: 'missing' | 'unwritable' | null
  /** The disk's free space, in bytes; null where it couldn't be read. */
  free: number | null
  /** Earlier places that still hold tasks' folders. */
  earlier: ReadonlyArray<{ readonly folder: string; readonly count: number }>
  onChoose: () => void
  onDefault: () => void
  onShow: () => void
  /** What went wrong just now: a pick refused, the folder that couldn't be shown. */
  error?: string | null
  text?: Partial<TaskFolderPlaceText>
}

/** The row's line: trouble first, with its dot; then the facts, each set apart by a middle dot. */
function Facts({ trouble, facts }: { trouble: string | null; facts: ReadonlyArray<string> }) {
  return (
    <span className={s.facts}>
      {trouble !== null && (
        <span className={s.trouble}>
          <span className={s.dot} aria-hidden="true" />
          {trouble}
        </span>
      )}
      {facts.map((fact) => (
        <span key={fact}>{fact}</span>
      ))}
    </span>
  )
}

/** Where new tasks' folders go: the place as a quiet menu at the row's end, and one line of facts under its name. */
export function TaskFolderPlace({
  crumbs,
  path,
  defaultPath,
  inUse,
  from,
  problem,
  free,
  earlier,
  onChoose,
  onDefault,
  onShow,
  error,
  text,
}: TaskFolderPlaceProps) {
  const t = { ...taskFolderPlaceText, ...text }
  const outside = from === 'environment' || from === 'sandboxed'
  const low = problem === null && free !== null && free < TASK_FOLDERS_LOW
  const trouble =
    problem === 'missing' ? t.missing(inUse) : problem === 'unwritable' ? t.unwritable(inUse) : low ? t.low(sizeOf(free)) : null
  const facts = [
    ...(trouble === null && free !== null ? [t.free(sizeOf(free))] : []),
    ...earlier.map((one) => t.earlier(one.count, one.folder)),
    ...(from === 'environment' ? [t.environment] : from === 'sandboxed' ? [t.sandboxed] : []),
  ]
  const places = from === 'default' || path === defaultPath ? [defaultPath] : [path, defaultPath]
  return (
    <SettingRow
      title={t.title}
      glyph={<Icon name="folder" size={15} />}
      note={<Facts trouble={trouble} facts={facts} />}
      {...(error === undefined || error === null
        ? {}
        : {
            under: (
              <Problem size="small" className={s.problem}>
                {error}
              </Problem>
            ),
          })}
    >
      {(ids) => (
        <Menu
          label={t.menu}
          align="end"
          width={320}
          trigger={
            <button
              type="button"
              className={s.place}
              title={path}
              disabled={outside}
              aria-labelledby={`${ids.labelledBy} ${ids.labelledBy}-place`}
              {...(ids.describedBy === undefined ? {} : { 'aria-describedby': ids.describedBy })}
            >
              <span id={`${ids.labelledBy}-place`} className={s.crumbs}>
                <span className={s.above}>{crumbs[0]}</span>
                <Icon name="chevron" size={10} className={s.sep} />
                <span className={s.name}>{crumbs[1]}</span>
              </span>
              {!outside && <Icon name="chevronD" size={12} className={s.caret} />}
            </button>
          }
        >
          {problem !== null && (
            <>
              <MenuItem icon="arrow" onSelect={onDefault}>
                {t.useInstead(defaultPath)}
              </MenuItem>
              <MenuSeparator />
            </>
          )}
          <MenuRadioGroup
            label={t.goIn}
            value={from === 'default' ? defaultPath : path}
            onChange={(value) => {
              if (value === defaultPath && from !== 'default') onDefault()
            }}
          >
            {places.map((one) => (
              <MenuRadioItem key={one} value={one} {...(one === defaultPath ? { hint: t.default } : {})}>
                <span className={s.path}>{one}</span>
              </MenuRadioItem>
            ))}
          </MenuRadioGroup>
          <MenuSeparator />
          <MenuItem icon="folder" onSelect={onChoose}>
            {t.choose}
          </MenuItem>
          <MenuItem icon="external" onSelect={onShow}>
            {t.show}
          </MenuItem>
        </Menu>
      )}
    </SettingRow>
  )
}
