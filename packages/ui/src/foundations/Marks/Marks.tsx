import { cx } from '../../lib/dom/cx'
import { Brand, BRANDS } from '../brands/brands'
import { Icon } from '../Icon/Icon'
import type { IconName } from '../Icon/icons'
import s from './Marks.module.css'

/*
 * A product's mark: a lab, a runtime, a place work comes from. Drawn in the
 * ink around it, never in brand colour (Linear's issue card colours the mark
 * itself). Like icons, marks are decoration: the text beside them names the
 * product. The drawings and the lookups live in foundations/brands.
 */

export interface BrandMarkProps {
  brand: Brand
  size?: number
  className?: string
}

export function BrandMark({ brand, size = 14, className }: BrandMarkProps) {
  const drawing = BRANDS[brand]
  return (
    <svg
      className={cx(s.mark, className)}
      viewBox={drawing.viewBox ?? '0 0 24 24'}
      width={size}
      height={size}
      fillRule={drawing.evenOdd ? 'evenodd' : 'nonzero'}
      // A tool's own mark may be drawn with an outline: in its units, or in screen pixels where it is fine-lined.
      {...(drawing.stroke === undefined && drawing.weight === undefined
        ? {}
        : { stroke: 'currentColor', strokeWidth: drawing.weight ?? drawing.stroke, strokeLinejoin: 'round' as const })}
      aria-hidden="true"
      focusable="false"
    >
      {drawing.paths.map((p, i) => (
        <path key={i} d={p.d} opacity={p.opacity} vectorEffect={drawing.weight === undefined ? undefined : 'non-scaling-stroke'} />
      ))}
    </svg>
  )
}

export interface BrandChipProps {
  /** Its mark; without one, a plug, as for an agent of the person's own. */
  brand?: Brand
  /** Without a brand, this in place of the plug: what the tile stands for, as a branch for git. */
  icon?: IconName
  /** The tile's side, in pixels; the mark is half of it. */
  size?: number
  className?: string
}

/** A mark on a small paper tile, for a product named beside it: an agent, a code host. */
export function BrandChip({ brand, icon = 'plug', size = 32, className }: BrandChipProps) {
  const mark = Math.round(size / 2)
  return (
    <span className={cx(s.chip, className)} style={{ width: size, height: size, borderRadius: Math.round(size * 0.28) }} aria-hidden="true">
      {brand === undefined ? <Icon name={icon} size={mark} /> : <BrandMark brand={brand} size={mark} />}
    </span>
  )
}
