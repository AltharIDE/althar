import { BORE, f, GROUND, icon, insetOutline, MARK, markAt, place, poly, scope } from './tile'

/*
 * Felt: a tree ornament made at the kitchen table. The mark cut from cream felt and sewn onto green felt with a red
 * running stitch just inside its edge and round its bore, and a red button sewn in the bore for the point. Felt's
 * nap is a fine noise; its cut edges are a little soft. In the Dock: green, cream, and a red dot where the point is.
 */

export function felt(): string {
  const q = scope()
  const P = markAt(512, 540, 30)
  const line = insetOutline(0.62)
  const run = `<path d="${poly(line)}" fill="none" stroke="url(#${q}-thread)" stroke-width="0.2" stroke-linecap="round" stroke-dasharray="0.5 0.42"/>`
  const runBore = `<circle cx="12" cy="14.4" r="2.42" fill="none" stroke="url(#${q}-thread)" stroke-width="0.2" stroke-linecap="round" stroke-dasharray="0.5 0.42"/>`
  // The button: red, domed, four holes and a cross of cream thread through them.
  const hole = (dx: number, dy: number) => `<circle cx="${12 + dx}" cy="${14.4 + dy}" r="0.11" fill="#5a0810"/>`
  const button = `<circle cx="12" cy="14.6" r="1.12" fill="#000" opacity="0.3" filter="url(#${q}-soft)"/>
<circle cx="12" cy="14.4" r="1.08" fill="url(#${q}-button)"/><circle cx="12" cy="14.4" r="0.82" fill="none" stroke="#8c0f19" stroke-width="0.07" opacity="0.6"/>
${hole(-0.28, -0.28)}${hole(0.28, -0.28)}${hole(-0.28, 0.28)}${hole(0.28, 0.28)}
<path d="M11.72 14.12L12.28 14.68M12.28 14.12L11.72 14.68" stroke="#f6efdd" stroke-width="0.12" stroke-linecap="round"/>`
  const defs = `<filter id="${q}-nap" x="0" y="0" width="100%" height="100%"><feTurbulence type="fractalNoise" baseFrequency="0.75" numOctaves="3" seed="11"/><feColorMatrix values="0 0 0 0 0  0 0 0 0 0  0 0 0 0 0  1.6 0 0 0 -0.55"/></filter>
<filter id="${q}-fluff" x="0" y="0" width="100%" height="100%"><feTurbulence type="fractalNoise" baseFrequency="0.6" numOctaves="2" seed="29"/><feColorMatrix values="0 0 0 0 1  0 0 0 0 1  0 0 0 0 1  1.8 0 0 0 -0.95"/></filter>
<filter id="${q}-fray" x="-5%" y="-5%" width="110%" height="110%"><feTurbulence type="fractalNoise" baseFrequency="1.6" numOctaves="2" seed="4" result="n"/><feDisplacementMap in="SourceGraphic" in2="n" scale="0.16" xChannelSelector="R" yChannelSelector="G"/></filter>
<filter id="${q}-under" x="-10%" y="-10%" width="120%" height="120%"><feGaussianBlur stdDeviation="0.22"/></filter>
<filter id="${q}-soft" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="0.12"/></filter>
<linearGradient id="${q}-cream" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fbf6ea"/><stop offset="1" stop-color="#e8dfca"/></linearGradient>
<linearGradient id="${q}-thread" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#e2343f"/><stop offset="1" stop-color="#b51d28"/></linearGradient>
<radialGradient id="${q}-button" cx="0.4" cy="0.35" r="0.75"><stop offset="0" stop-color="#ff6b70"/><stop offset="0.5" stop-color="#d21f2b"/><stop offset="1" stop-color="#8a0c16"/></radialGradient>
<linearGradient id="${q}-ribbon" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#9c1520"/><stop offset="0.5" stop-color="#e2343f"/><stop offset="1" stop-color="#9c1520"/></linearGradient>
<filter id="${q}-ribbonsh"><feGaussianBlur stdDeviation="5"/></filter>
<clipPath id="${q}-cut"><path d="${MARK}" clip-rule="evenodd"/></clipPath>
<clipPath id="${q}-cutTile"><path d="${MARK}" clip-rule="evenodd" transform="${place(P)}"/></clipPath>
<radialGradient id="${q}-glow" cx="0.5" cy="0.42" r="0.7"><stop offset="0" stop-color="#fff" stop-opacity="0.08"/><stop offset="1" stop-color="#000" stop-opacity="0.22"/></radialGradient>`
  const nap = (opacity: number) =>
    `<rect x="100" y="100" width="824" height="824" filter="url(#${q}-nap)" opacity="${opacity}"/><rect x="100" y="100" width="824" height="824" filter="url(#${q}-fluff)" opacity="${opacity * 0.5}"/>`
  const piece = `<g transform="${place(P)}">
<path d="${MARK}" fill-rule="evenodd" fill="#031a0b" opacity="0.7" transform="translate(0.05 0.3)" filter="url(#${q}-under)"/>
<g filter="url(#${q}-fray)"><path d="${MARK}" fill-rule="evenodd" fill="url(#${q}-cream)"/></g>
<g clip-path="url(#${q}-cut)"><path d="${BORE}" fill="none" stroke="#000" stroke-width="0.3" opacity="0.12" transform="translate(0 0.12)"/></g>
${run}${runBore}${button}
</g>`
  // It hangs from a loop of red ribbon sewn to its tip.
  const tip = P.ty + 5.53 * P.s
  const ribbon = `<path d="M512 ${f(tip + 18)}C470 ${f(tip - 60)} 472 96 512 96C552 96 554 ${f(tip - 60)} 512 ${f(tip + 18)}" fill="none" stroke="#06200f" stroke-width="22" opacity="0.35" transform="translate(3 8)" filter="url(#${q}-ribbonsh)"/><path d="M512 ${f(tip + 18)}C470 ${f(tip - 60)} 472 96 512 96C552 96 554 ${f(tip - 60)} 512 ${f(tip + 18)}" fill="none" stroke="url(#${q}-ribbon)" stroke-width="18"/>`
  const body = `${nap(0.32)}<rect x="100" y="100" width="824" height="824" fill="url(#${q}-glow)"/>${ribbon}${piece}<g clip-path="url(#${q}-cutTile)">${nap(0.4)}</g>`
  return icon(q, GROUND.green, { defs, body })
}
