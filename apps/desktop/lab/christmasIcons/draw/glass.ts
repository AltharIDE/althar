import { f, GROUND, type Ground, icon, MARK, markAt, place, rng, scope } from './tile'

/*
 * Glass and light: the things on a mantelpiece at night. A snow globe with the mark standing in it; a red glass
 * bauble with the mark painted on it, hung on green; and the mark as a tree, green, strung with lights, a star on
 * its tip and a red bauble hung in its bore for the point. Gloss is a few soft highlights, never a gradient for its
 * own sake; each holds as one shape in the Dock.
 */

/* ---- Snow globe ------------------------------------------------------------------------ */

interface Globe {
  readonly ground: Ground
  readonly water: readonly [string, string]
  readonly room: string
  readonly lit: boolean
}

function globe(look: Globe): string {
  const q = scope()
  const rand = rng(look.lit ? 77 : 31)
  const cx = 512
  const cy = 446
  const R = 292
  const P = markAt(512, 470, 18.5)
  const foot = P.ty + 19.2 * P.s
  // Snow in the water: still, as just shaken and settling.
  let snow = ''
  for (let tries = 0, n = 0; n < 46 && tries < 3000; tries++) {
    const a = rand() * Math.PI * 2
    const d = Math.sqrt(rand()) * (R - 26)
    const x = cx + Math.cos(a) * d
    const y = cy + Math.sin(a) * d
    if (y > foot - 6) continue
    const u = (x - P.tx) / P.s
    const v = (y - P.ty) / P.s
    if (v > 4.6 && v < 20 && Math.abs(u - 12) < 1.6 + ((v - 5.53) / 13.67) * 8.4) continue
    const r = 3 + rand() * 6.5
    snow += `<circle cx="${f(x)}" cy="${f(y)}" r="${f(r)}" fill="#fff" opacity="${f(0.55 + rand() * 0.45)}"/>`
    n++
  }
  const mound = `M${cx - R} ${f(foot - 6)}C${cx - 220} ${f(foot - 26)} ${cx - 150} ${f(foot + 2)} ${cx} ${f(foot + 2)}C${cx + 150} ${f(foot + 2)} ${cx + 220} ${f(foot - 30)} ${cx + R} ${f(foot - 8)}L${cx + R} ${cy + R}L${cx - R} ${cy + R}Z`
  const baseTop = cy + R * 0.82
  const base = `M${cx - 214} ${f(baseTop)}L${cx + 214} ${f(baseTop)}C${cx + 236} ${f(baseTop + 70)} ${cx + 252} ${f(baseTop + 140)} ${cx + 262} ${f(baseTop + 168)}Q${cx + 264} ${f(baseTop + 184)} ${cx + 246} ${f(baseTop + 186)}L${cx - 246} ${f(baseTop + 186)}Q${cx - 264} ${f(baseTop + 184)} ${cx - 262} ${f(baseTop + 168)}C${cx - 252} ${f(baseTop + 140)} ${cx - 236} ${f(baseTop + 70)} ${cx - 214} ${f(baseTop)}Z`
  const lamp = look.lit
    ? `<circle cx="12" cy="14.4" r="3.2" fill="url(#${q}-halo)"/><circle cx="12" cy="14.4" r="1.8" fill="url(#${q}-lamp)"/>`
    : ''
  const defs = `<radialGradient id="${q}-water" cx="0.42" cy="0.32" r="0.8"><stop offset="0" stop-color="${look.water[0]}"/><stop offset="1" stop-color="${look.water[1]}"/></radialGradient>
<radialGradient id="${q}-room" cx="0.5" cy="0.36" r="0.75"><stop offset="0" stop-color="${look.room}" stop-opacity="${look.lit ? 0.16 : 0.0}"/><stop offset="1" stop-color="${look.room}" stop-opacity="0"/></radialGradient>
<linearGradient id="${q}-mound" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ffffff"/><stop offset="1" stop-color="#c9d0fb"/></linearGradient>
<linearGradient id="${q}-base" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#d42a35"/><stop offset="0.55" stop-color="#a5121d"/><stop offset="1" stop-color="#6a0810"/></linearGradient>
<linearGradient id="${q}-baseSide" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#000" stop-opacity="0.35"/><stop offset="0.25" stop-color="#000" stop-opacity="0"/><stop offset="0.42" stop-color="#fff" stop-opacity="0.22"/><stop offset="0.6" stop-color="#fff" stop-opacity="0"/><stop offset="1" stop-color="#000" stop-opacity="0.4"/></linearGradient>
<linearGradient id="${q}-gold" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#8a5f14"/><stop offset="0.35" stop-color="#ffe29a"/><stop offset="0.6" stop-color="#d9a33c"/><stop offset="1" stop-color="#7a5210"/></linearGradient>
<radialGradient id="${q}-sheen" cx="0.3" cy="0.24" r="0.5"><stop offset="0" stop-color="#fff" stop-opacity="0.55"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></radialGradient>
<radialGradient id="${q}-edge" cx="0.5" cy="0.5" r="0.5"><stop offset="0.82" stop-color="#000" stop-opacity="0"/><stop offset="1" stop-color="#000" stop-opacity="0.28"/></radialGradient>
<linearGradient id="${q}-rim" x1="0.2" y1="0" x2="0.8" y2="1"><stop offset="0" stop-color="#fff" stop-opacity="0.9"/><stop offset="0.45" stop-color="#fff" stop-opacity="0.12"/><stop offset="1" stop-color="#fff" stop-opacity="0.5"/></linearGradient>
<clipPath id="${q}-in"><circle cx="${cx}" cy="${cy}" r="${R}"/></clipPath>
<filter id="${q}-blur"><feGaussianBlur stdDeviation="16"/></filter>
<filter id="${q}-blur4"><feGaussianBlur stdDeviation="4"/></filter>
<radialGradient id="${q}-halo"><stop offset="0.45" stop-color="#ffcf6a" stop-opacity="0.55"/><stop offset="1" stop-color="#ffcf6a" stop-opacity="0"/></radialGradient>
<radialGradient id="${q}-lamp" cx="0.5" cy="0.45" r="0.6"><stop offset="0" stop-color="#fff6d8"/><stop offset="0.6" stop-color="#ffd677"/><stop offset="1" stop-color="#f0a83a"/></radialGradient>`
  const inside = `<g clip-path="url(#${q}-in)">
<rect x="${cx - R}" y="${cy - R}" width="${2 * R}" height="${2 * R}" fill="url(#${q}-water)"/>
<path d="${mound}" fill="url(#${q}-mound)"/>
<ellipse cx="${f(P.tx + 4.6 * P.s)}" cy="${f(foot + 1)}" rx="22" ry="5" fill="#1f2bd0" opacity="0.35" filter="url(#${q}-blur4)"/><ellipse cx="${f(P.tx + 19.4 * P.s)}" cy="${f(foot + 1)}" rx="22" ry="5" fill="#1f2bd0" opacity="0.35" filter="url(#${q}-blur4)"/>
<g transform="${place(P)}">${lamp}<g filter="url(#${q}-sh)"><path d="${MARK}" fill-rule="evenodd" fill="url(#${q}-p)"/></g></g>
${snow}
<circle cx="${cx}" cy="${cy}" r="${R}" fill="url(#${q}-edge)"/>
</g>`
  const glass = `<circle cx="${cx}" cy="${cy}" r="${R}" fill="url(#${q}-sheen)"/>
<path d="M${cx - R * 0.78} ${f(cy - R * 0.2)}A${R * 0.84} ${R * 0.84} 0 0 1 ${f(cx - R * 0.12)} ${f(cy - R * 0.82)}" fill="none" stroke="#fff" stroke-width="16" stroke-linecap="round" opacity="0.55" filter="url(#${q}-blur4)"/>
<circle cx="${f(cx - R * 0.5)}" cy="${f(cy - R * 0.56)}" r="15" fill="#fff" opacity="0.9" filter="url(#${q}-blur4)"/>
<circle cx="${cx}" cy="${cy}" r="${R - 1.5}" fill="none" stroke="url(#${q}-rim)" stroke-width="3"/>`
  const plinth = `<ellipse cx="${cx}" cy="${f(baseTop + 196)}" rx="290" ry="26" fill="#000" opacity="${look.lit ? 0.6 : 0.3}" filter="url(#${q}-blur)"/>
<path d="${base}" fill="url(#${q}-base)"/><path d="${base}" fill="url(#${q}-baseSide)"/>
<rect x="${cx - 222}" y="${f(baseTop - 2)}" width="444" height="26" rx="6" fill="url(#${q}-gold)"/>
<rect x="${cx - 256}" y="${f(baseTop + 150)}" width="512" height="18" rx="5" fill="url(#${q}-gold)" opacity="0.95"/>`
  const room = `<rect x="100" y="100" width="824" height="824" fill="url(#${q}-room)"/>`
  return icon(q, look.ground, { defs, body: room + inside + glass + plinth })
}

export const snowGlobe = (): string => globe({ ground: GROUND.paper, water: ['#4655ff', '#1f2bd0'], room: '#ffffff', lit: false })
export const nightGlobe = (): string => globe({ ground: GROUND.ink, water: ['#2a37d8', '#0f1673'], room: '#ffc870', lit: true })

/* ---- Bauble ----------------------------------------------------------------------------- */

export function bauble(): string {
  const q = scope()
  const cx = 512
  const cy = 566
  const R = 262
  const capTop = cy - R - 40
  const P = markAt(cx, cy + 14, 17.6)
  const defs = `<radialGradient id="${q}-velvet" cx="0.5" cy="0.4" r="0.75"><stop offset="0" stop-color="#2a8a55"/><stop offset="0.7" stop-color="#155a34"/><stop offset="1" stop-color="#0b3a20"/></radialGradient>
<radialGradient id="${q}-glass" cx="0.36" cy="0.3" r="0.82"><stop offset="0" stop-color="#ff7a7e"/><stop offset="0.28" stop-color="#e2232f"/><stop offset="0.72" stop-color="#9c0d18"/><stop offset="1" stop-color="#4c040a"/></radialGradient>
<radialGradient id="${q}-bounce" cx="0.6" cy="0.98" r="0.45"><stop offset="0" stop-color="#ff8a7a" stop-opacity="0.55"/><stop offset="1" stop-color="#ff8a7a" stop-opacity="0"/></radialGradient>
<linearGradient id="${q}-gold" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#7a5210"/><stop offset="0.3" stop-color="#ffe7a8"/><stop offset="0.55" stop-color="#d9a33c"/><stop offset="1" stop-color="#6e4a0e"/></linearGradient>
<linearGradient id="${q}-paint" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fffaf0"/><stop offset="1" stop-color="#eadfc8"/></linearGradient>
<clipPath id="${q}-ball"><circle cx="${cx}" cy="${cy}" r="${R}"/></clipPath>
<filter id="${q}-blur"><feGaussianBlur stdDeviation="18"/></filter>
<filter id="${q}-blur6"><feGaussianBlur stdDeviation="6"/></filter>
<filter id="${q}-paintsh" x="-10%" y="-10%" width="120%" height="120%"><feGaussianBlur in="SourceAlpha" stdDeviation="0.12" result="b"/><feOffset in="b" dy="0.14" result="o"/><feFlood flood-color="#3a0006" flood-opacity="0.5"/><feComposite in2="o" operator="in"/><feMerge><feMergeNode/><feMergeNode in="SourceGraphic"/></feMerge></filter>`
  const ball = `<ellipse cx="${cx + 18}" cy="${cy + R - 10}" rx="${R * 0.9}" ry="44" fill="#021a0b" opacity="0.55" filter="url(#${q}-blur)"/>
<circle cx="${cx}" cy="${cy}" r="${R}" fill="url(#${q}-glass)"/>
<g clip-path="url(#${q}-ball)">
<g transform="${place(P)}" filter="url(#${q}-paintsh)"><path d="${MARK}" fill-rule="evenodd" fill="url(#${q}-paint)"/></g>
<circle cx="${cx}" cy="${cy}" r="${R}" fill="url(#${q}-bounce)"/>
<path d="M${cx - R * 0.72} ${f(cy - R * 0.06)}A${R * 0.78} ${R * 0.78} 0 0 1 ${f(cx - R * 0.08)} ${f(cy - R * 0.74)}" fill="none" stroke="#fff" stroke-width="22" stroke-linecap="round" opacity="0.42" filter="url(#${q}-blur6)"/>
<rect x="${f(cx - R * 0.6)}" y="${f(cy - R * 0.66)}" width="62" height="46" rx="16" transform="rotate(-28 ${f(cx - R * 0.6)} ${f(cy - R * 0.66)})" fill="#fff" opacity="0.85" filter="url(#${q}-blur6)"/>
</g>`
  const cap = `<path d="M${cx} 92L${cx} ${capTop - 18}" stroke="#e8c56e" stroke-width="5"/>
<path d="M${cx - 22} ${capTop + 4}C${cx - 22} ${capTop - 40} ${cx + 22} ${capTop - 40} ${cx + 22} ${capTop + 4}" fill="none" stroke="url(#${q}-gold)" stroke-width="9"/>
<rect x="${cx - 52}" y="${capTop}" width="104" height="54" rx="10" fill="url(#${q}-gold)"/>
${[-30, -10, 10, 30].map((d) => `<rect x="${cx + d - 2}" y="${capTop + 8}" width="4" height="38" rx="2" fill="#6e4a0e" opacity="0.45"/>`).join('')}
<path d="M${cx - 60} ${capTop + 52}Q${cx} ${capTop + 66} ${cx + 60} ${capTop + 52}L${cx + 52} ${capTop + 44}L${cx - 52} ${capTop + 44}Z" fill="#6e4a0e" opacity="0.8"/>`
  const body = `<rect x="100" y="100" width="824" height="824" fill="url(#${q}-velvet)"/>${ball}${cap}`
  return icon(q, GROUND.green, { defs, body })
}

/* ---- Tannenbaum ------------------------------------------------------------------------- */

export function tree(): string {
  const q = scope()
  const P = markAt(512, 560, 30.5)
  const rand = rng(1612)
  // Two swags of lights across the tree, sagging between the faces, and a bulb every so often along them.
  const swag = (v0: number, v1: number, sag: number): Array<[number, number]> => {
    const pts: Array<[number, number]> = []
    const halfAt = (v: number) => 0.42 + ((v - 5.53) / 13.67) * 7.7
    const a: [number, number] = [12 - halfAt(v0) - 0.2, v0]
    const b: [number, number] = [12 + halfAt(v1) + 0.2, v1]
    for (let i = 0; i <= 40; i++) {
      const t = i / 40
      pts.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t + Math.sin(Math.PI * t) * sag])
    }
    return pts
  }
  const swags = [swag(8.6, 10.6, 0.7), swag(11.6, 15.6, 1.4), swag(15.4, 18.3, 1.1)]
  const wire = swags
    .map(
      (pts) =>
        `<path d="M${pts.map(([u, v]) => `${f(u)} ${f(v)}`).join('L')}" fill="none" stroke="#0a2a16" stroke-width="0.09" opacity="0.8"/>`,
    )
    .join('')
  const BULBS = ['#ffd36a', '#ff6b5a', '#ffe9b0', '#ffd36a', '#8fd8ff']
  let bulbs = ''
  swags.forEach((pts, k) => {
    const n = [4, 6, 7][k]!
    for (let i = 1; i < n; i++) {
      const [u, v] = pts[Math.round((i / n) * 40)]!
      const c = BULBS[Math.floor(rand() * BULBS.length)]!
      bulbs += `<circle cx="${f(u)}" cy="${f(v)}" r="1.1" fill="${c}" opacity="0.45" filter="url(#${q}-glowU)"/><circle cx="${f(u)}" cy="${f(v + 0.08)}" r="0.34" fill="${c}"/><circle cx="${f(u - 0.08)}" cy="${f(v - 0.02)}" r="0.12" fill="#fff" opacity="0.9"/>`
    }
  })
  // A star on the tip, and a bauble hung in the bore for the point.
  const tipX = P.tx + 12 * P.s
  const tipY = P.ty + 5.53 * P.s
  const star = (() => {
    const pts: string[] = []
    const R = 62
    for (let i = 0; i < 10; i++) {
      const a = ((-90 + i * 36) * Math.PI) / 180
      const r = i % 2 ? R * 0.45 : R
      pts.push(`${f(tipX + r * Math.cos(a))} ${f(tipY - 30 + r * Math.sin(a))}`)
    }
    return `<circle cx="${tipX}" cy="${f(tipY - 30)}" r="130" fill="url(#${q}-starGlow)"/><path d="M${pts.join('L')}Z" fill="url(#${q}-star)" stroke="#f2c050" stroke-width="7" stroke-linejoin="round"/>`
  })()
  const ornament = `<path d="M12 12.6L12 13.55" stroke="#e8c56e" stroke-width="0.07"/><rect x="11.82" y="13.45" width="0.36" height="0.3" rx="0.06" fill="#e8c56e"/><circle cx="12" cy="14.55" r="0.86" fill="url(#${q}-red)"/><circle cx="11.74" cy="14.28" r="0.2" fill="#fff" opacity="0.8"/>`
  const bokeh = Array.from({ length: 14 }, () => {
    const x = 120 + rand() * 784
    const y = 120 + rand() * 784
    const r = 22 + rand() * 34
    return `<circle cx="${f(x)}" cy="${f(y)}" r="${f(r)}" fill="#ffd27a" opacity="${f(0.06 + rand() * 0.1)}" filter="url(#${q}-bokeh)"/>`
  }).join('')
  const defs = `<radialGradient id="${q}-room" cx="0.5" cy="0.55" r="0.75"><stop offset="0" stop-color="#1e2678"/><stop offset="1" stop-color="#0a0e3a"/></radialGradient>
<filter id="${q}-bokeh" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="3"/></filter>
<linearGradient id="${q}-fir" x1="0" y1="0" x2="0.3" y2="1"><stop offset="0" stop-color="#55c983"/><stop offset="1" stop-color="#1f8a4c"/></linearGradient>
<radialGradient id="${q}-starGlow"><stop offset="0" stop-color="#ffd36a" stop-opacity="0.5"/><stop offset="1" stop-color="#ffd36a" stop-opacity="0"/></radialGradient>
<linearGradient id="${q}-star" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff1bf"/><stop offset="1" stop-color="#ffc43d"/></linearGradient>
<radialGradient id="${q}-red" cx="0.38" cy="0.34" r="0.75"><stop offset="0" stop-color="#ff7a7e"/><stop offset="0.5" stop-color="#d8202c"/><stop offset="1" stop-color="#6a0610"/></radialGradient>
<radialGradient id="${q}-warm" cx="0.5" cy="0.5" r="0.5"><stop offset="0" stop-color="#ffb84a" stop-opacity="0.34"/><stop offset="1" stop-color="#ffb84a" stop-opacity="0"/></radialGradient>
<filter id="${q}-glowU" x="-100%" y="-100%" width="300%" height="300%"><feGaussianBlur stdDeviation="0.35"/></filter>
<filter id="${q}-tsh" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur in="SourceAlpha" stdDeviation="0.3" result="b"/><feOffset in="b" dy="0.3" result="o"/><feFlood flood-color="#000" flood-opacity="0.55"/><feComposite in2="o" operator="in"/><feMerge><feMergeNode/><feMergeNode in="SourceGraphic"/></feMerge></filter>
<clipPath id="${q}-fir-clip"><path d="${MARK}" clip-rule="evenodd"/></clipPath>`
  const body = `<rect x="100" y="100" width="824" height="824" fill="url(#${q}-room)"/>${bokeh}<circle cx="512" cy="560" r="420" fill="url(#${q}-warm)"/>
<g transform="${place(P)}"><g filter="url(#${q}-tsh)"><path d="${MARK}" fill-rule="evenodd" fill="url(#${q}-fir)"/></g><g clip-path="url(#${q}-fir-clip)">${wire}</g>${bulbs}${ornament}</g>${star}`
  return icon(q, GROUND.lapis, { defs, body })
}
