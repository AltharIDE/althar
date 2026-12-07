import { modKey } from '../../foundations/keys'
import { Room } from '../../foundations/vocabulary'
import { Segmented, type SegmentedOption } from '../../primitives/Segmented/Segmented'

/*
 * The project window's only navigation: Tasks (the conversation and the board,
 * either or both, as its layout says: PaneLayout), its artifacts beside it,
 * the two switched between most, then its automations, or the project's
 * settings in their place. A dot says the conversation has news while you are
 * elsewhere; a violet one that something waits on you there: an artifact that
 * finished something you haven't opened, an automation that paused itself,
 * or something in the settings, such as a connection to sign in again; a
 * cobalt one that an artifact is still being drawn. What waits on you in the
 * work isn't the board's: the chip beside it says it, whichever view is on. A
 * task has no place here: it takes the window, and its bar goes back with a
 * BackCrumb.
 * In the app the views are a project's header's faces (ProjectHeader), drawn
 * from roomOptions; the switch on its own is for a bar of its own.
 * The shortcuts are the consumer's to bind; the switch names them.
 */

export interface RoomSwitchText {
  label: string
  room: Record<Room, string>
  /** The shortcut, as the tooltip shows it: ⌘1; empty where there is none. */
  key: (n: number) => string
  news: string
  yours: string
  /** An artifact finished something you haven't opened. */
  ready: string
  /** An artifact is being drawn. */
  drawing: string
}

export const roomSwitchText: RoomSwitchText = {
  label: 'View',
  room: {
    [Room.Both]: 'Tasks',
    [Room.Talk]: 'Conversation',
    [Room.Board]: 'Board',
    [Room.Automations]: 'Automations',
    [Room.Artifacts]: 'Artifacts',
    [Room.Settings]: 'Settings',
  },
  key: (n) => modKey(String(n)),
  news: 'new messages',
  yours: 'needs you',
  ready: 'new to you',
  drawing: 'being drawn',
}

/** The views it offers: Tasks, with either pane or both, is one; Artifacts beside it, the two switched between most. */
const ROOMS = [Room.Both, Room.Artifacts, Room.Automations, Room.Settings] as const

/** The view a switch shows as on: Tasks, with either pane or both. */
export const roomFace = (room: Room): Room => (room === Room.Talk || room === Room.Board ? Room.Both : room)

export interface RoomSwitchProps {
  value: Room
  onChange: (room: Room) => void
  /** The conversation has something you haven't seen. */
  news?: boolean
  /** Something in the project's settings waits on you. */
  needsYou?: boolean
  /** One of its automations paused itself, and says why. */
  automationsNeedYou?: boolean
  /** Its artifacts: one finished something you haven't opened (new), or, with none new, one is being drawn (drawing). */
  artifacts?: ArtifactsNews
  className?: string
  text?: Partial<RoomSwitchText>
}

/** What the project's artifacts hold for you: one new to you, or, with none, one being drawn; null for neither. */
export type ArtifactsNews = 'new' | 'drawing' | null

export interface RoomOptionsOf {
  news?: boolean
  needsYou?: boolean
  automationsNeedYou?: boolean
  artifacts?: ArtifactsNews
  text?: Partial<RoomSwitchText>
}

/** The views as a switch's options, each with its dot: the switch's own, and a project's header's faces (ProjectHeader). */
export function roomOptions({ news, needsYou, automationsNeedYou, artifacts = null, text }: RoomOptionsOf = {}): SegmentedOption<Room>[] {
  const t = { ...roomSwitchText, ...text }
  const yours = (room: Room) => (room === Room.Settings && needsYou === true) || (room === Room.Automations && automationsNeedYou === true)
  const dotOf = (room: Room): Pick<SegmentedOption<Room>, 'dot' | 'dotLabel'> =>
    room === Room.Both && news === true
      ? { dot: 'new', dotLabel: t.news }
      : room === Room.Artifacts && artifacts === 'new'
        ? { dot: 'yours', dotLabel: t.ready }
        : room === Room.Artifacts && artifacts === 'drawing'
          ? { dot: 'live', dotLabel: t.drawing }
          : yours(room)
            ? { dot: 'yours', dotLabel: t.yours }
            : {}
  return ROOMS.map((room, i) => {
    const key = t.key(i + 1)
    return {
      value: room,
      label: t.room[room],
      // Its name is on it; a tooltip only says its shortcut, where it has one.
      ...(key === '' ? {} : { tooltip: { label: t.room[room], kbd: key } }),
      ...dotOf(room),
    }
  })
}

export function RoomSwitch({ value, onChange, news, needsYou, automationsNeedYou, artifacts, className, text }: RoomSwitchProps) {
  const t = { ...roomSwitchText, ...text }
  return (
    <Segmented
      label={t.label}
      value={roomFace(value)}
      onChange={onChange}
      className={className}
      options={roomOptions({
        ...(news === undefined ? {} : { news }),
        ...(needsYou === undefined ? {} : { needsYou }),
        ...(automationsNeedYou === undefined ? {} : { automationsNeedYou }),
        ...(artifacts === undefined ? {} : { artifacts }),
        ...(text === undefined ? {} : { text }),
      })}
    />
  )
}
