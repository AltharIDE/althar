import type { ReactNode } from 'react'

import t from './Texture.module.css'

/*
 * PROTOTYPE (heroLab): one more layer under the page's sections, a texture,
 * four ways, the lab's bar picking one (F to I). F, Plain: as it is. G,
 * Grain: the paper's tooth, a fine grain over the whole page, as print has
 * it. H, Rules: the page drawn as a sheet, hairlines down the measure's
 * sides, a rule across at each section's head with a cross where they meet,
 * and the section's number by it. I, Hatch: the footer's engraving lent to
 * the frames the drawings stand in, their flat tint ruled in fine diagonal
 * lines (--hatch, read by the features' frames, the review's and its
 * steps').
 */

export type TextureKind = 'plain' | 'grain' | 'rules' | 'hatch'

/** The sections the texture lies under, from the features to the page's last screens. */
export function Texture({ kind, children }: { kind: TextureKind; children: ReactNode }) {
  return (
    <div className={t.body} data-texture={kind}>
      {kind === 'rules' && <span className={t.sides} aria-hidden="true" />}
      {kind === 'grain' && <span className={t.grain} aria-hidden="true" />}
      {children}
    </div>
  )
}

/** Where one section ends and the next begins, ruled, with the next's number and name: drawn only where the texture is Rules. */
export function Join({ kind, n, name }: { kind: TextureKind; n: number; name: string }) {
  if (kind !== 'rules') return null
  return (
    <div className={t.join} aria-hidden="true">
      <span className={t.across} />
      <span className={t.label}>
        <b>{String(n).padStart(2, '0')}</b>
        {name}
      </span>
    </div>
  )
}
