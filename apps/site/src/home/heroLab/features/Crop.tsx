import x from './Crop.module.css'
import { type Region, shot, type ShotId } from './screens'

/** PROTOTYPE (heroLab): a part of one of the app's real screens, at the size its box gives it, drawn from the close picture. */
export function Crop({ id, region, className }: { id: ShotId; region: Region; className?: string }) {
  const s = shot(id)
  return (
    <div
      className={className ? `${x.crop} ${className}` : x.crop}
      style={{ aspectRatio: `${region.w * s.width} / ${region.h * s.height}` }}
    >
      <img
        src={s.two}
        alt=""
        decoding="async"
        style={{ width: `${10_000 / region.w}%`, left: `${(-region.x / region.w) * 100}%`, top: `${(-region.y / region.h) * 100}%` }}
      />
    </div>
  )
}
