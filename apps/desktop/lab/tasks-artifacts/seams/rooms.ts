import { Room } from '../../../../../packages/ui/src/foundations/vocabulary'
import type { SegmentedOption } from '../../../../../packages/ui/src/primitives/Segmented/Segmented'

/*
 * The project's views as the switch offers them (RoomSwitch's roomOptions,
 * changed): Tasks, Artifacts, Automations, Settings. Tasks is the home as it
 * was, the conversation and the board, either or both.
 *
 * Its dots: the conversation's news on Tasks, as today; violet on Artifacts
 * where one finished something you haven't opened, as on Automations and
 * Settings where one waits on you; cobalt there while one still draws and
 * nothing is new (lab.module.css), as work in motion is.
 */

export type ArtifactsDot = 'fresh' | 'drawing' | null

export interface Dots {
  readonly news: boolean
  readonly settingsNeedYou: boolean
  readonly automationsNeedYou: boolean
  readonly artifacts: ArtifactsDot
}

const ROOMS = [Room.Both, Room.Artifacts, Room.Automations, Room.Settings] as const

const WORDS: Readonly<Record<(typeof ROOMS)[number], string>> = {
  [Room.Both]: 'Tasks',
  [Room.Artifacts]: 'Artifacts',
  [Room.Automations]: 'Automations',
  [Room.Settings]: 'Settings',
}

export function labRoomOptions(dots: Dots): SegmentedOption<Room>[] {
  return ROOMS.map((room) => {
    const dot: Pick<SegmentedOption<Room>, 'dot' | 'dotLabel'> = room === Room.Both && dots.news
      ? { dot: 'new', dotLabel: 'new messages' }
      : room === Room.Artifacts && dots.artifacts === 'fresh'
        ? { dot: 'yours', dotLabel: 'ready to view' }
        : room === Room.Artifacts && dots.artifacts === 'drawing'
          ? { dot: 'new', dotLabel: 'drawing' }
          : (room === Room.Settings && dots.settingsNeedYou) || (room === Room.Automations && dots.automationsNeedYou)
            ? { dot: 'yours', dotLabel: 'needs you' }
            : {}
    return { value: room, label: WORDS[room], ...dot }
  })
}
