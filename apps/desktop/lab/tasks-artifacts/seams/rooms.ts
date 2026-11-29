import { Room } from '../../../../../packages/ui/src/foundations/vocabulary'
import type { SegmentedOption } from '../../../../../packages/ui/src/primitives/Segmented/Segmented'
import type { Control, Name } from '../state'

/*
 * The project's views as the switch offers them, as each direction has them
 * (RoomSwitch's roomOptions, changed). A: Tasks, Artifacts, Automations,
 * Settings, in words. B: Tasks and Artifacts in words, Automations and
 * Settings as icons at the end. C: Tasks, Artifacts, Settings, Automations
 * gone into ⋯. The first is the home as it was, the conversation and the
 * board, either or both, under its new name.
 *
 * Its dots: the conversation's news on the first, as today; on Artifacts,
 * what finished that you haven't opened (new), or what still draws (live);
 * violet on Automations and Settings where one waits on you.
 */

export type ArtifactsDot = 'fresh' | 'drawing' | null

export interface Dots {
  readonly news: boolean
  readonly settingsNeedYou: boolean
  readonly automationsNeedYou: boolean
  readonly artifacts: ArtifactsDot
}

const WORDS = {
  [Room.Automations]: 'Automations',
  [Room.Artifacts]: 'Artifacts',
  [Room.Settings]: 'Settings',
} as const

/** Which views the switch has, in order, as each direction lays them. */
export const roomsOf = (control: Control): ReadonlyArray<Room> =>
  control === 'c' ? [Room.Both, Room.Artifacts, Room.Settings] : [Room.Both, Room.Artifacts, Room.Automations, Room.Settings]

export function labRoomOptions(control: Control, name: Name, dots: Dots): SegmentedOption<Room>[] {
  const iconed = (room: Room) => control === 'b' && (room === Room.Automations || room === Room.Settings)
  return roomsOf(control).map((room) => {
    const label = room === Room.Both ? name : WORDS[room as keyof typeof WORDS]
    const dot: Pick<SegmentedOption<Room>, 'dot' | 'dotLabel'> = room === Room.Both && dots.news
      ? { dot: 'new', dotLabel: 'new messages' }
      : room === Room.Artifacts && dots.artifacts === 'fresh'
        ? { dot: 'new', dotLabel: 'new to you' }
        : room === Room.Artifacts && dots.artifacts === 'drawing'
          ? { dot: 'new', dotLabel: 'drawing' }
          : (room === Room.Settings && dots.settingsNeedYou) || (room === Room.Automations && dots.automationsNeedYou)
            ? { dot: 'yours', dotLabel: 'needs you' }
            : {}
    return {
      value: room,
      label,
      ...(iconed(room) ? { icon: room === Room.Automations ? 'automation' : 'gear', tooltip: { label } } : {}),
      ...dot,
    }
  })
}
