import { Segmented, Switch } from '@althar/ui/primitives'

import { type Direction, DIRECTIONS } from './Compare'
import s from './ProtoBar.module.css'

/** The prototype's bar, along the window's foot: the directions, A to D, and the longest names. Not part of any direction. */
export function ProtoBar({
  dir,
  onDir,
  longest,
  onLongest,
}: {
  dir: Direction
  onDir: (dir: Direction) => void
  longest: boolean
  onLongest: (on: boolean) => void
}) {
  return (
    <aside className={`ch-root ${s.bar}`} aria-label="Prototype">
      <Segmented
        label="Direction"
        value={dir}
        onChange={onDir}
        options={DIRECTIONS.map((d) => ({ value: d.id, label: d.name, kbd: d.id.toUpperCase() }))}
      />
      <span className={s.longest}>
        <span id="proto-longest">Longest names</span>
        <Switch checked={longest} onChange={onLongest} labelledBy="proto-longest" />
      </span>
    </aside>
  )
}
