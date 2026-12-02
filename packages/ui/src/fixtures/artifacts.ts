/*
 * An artifact as its picture shows it: a set of store screenshots, four
 * directions of phone frames on Althar's ground, as an artifact's chat might
 * draw them. Made up for the stories, as an SVG.
 */

const frame = (x: number, fill: string, ink: string) =>
  `<rect x="${x}" y="40" width="92" height="200" rx="10" fill="${fill}"/>` +
  `<rect x="${x + 10}" y="54" width="62" height="9" rx="3" fill="${ink}" opacity=".7"/>` +
  `<rect x="${x + 10}" y="68" width="40" height="9" rx="3" fill="${ink}" opacity=".7"/>` +
  `<rect x="${x + 14}" y="98" width="64" height="150" rx="10" fill="#1b1a17"/>` +
  `<rect x="${x + 18}" y="104" width="56" height="140" rx="7" fill="#f4f2ec"/>` +
  [0, 1, 2, 3].map((i) => `<rect x="${x + 24}" y="${118 + i * 22}" width="44" height="14" rx="3" fill="#fff"/>`).join('')

/** Store screenshots, four directions side by side. */
export const STORE_SHOTS = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 280"><rect width="480" height="280" fill="#ebe7de"/>` +
    frame(20, '#f6f1e6', '#1b1a17') +
    frame(132, '#2b3bff', '#ffffff') +
    frame(244, '#fbfaf7', '#1b1a17') +
    frame(356, '#121218', '#f3efe6') +
    `</svg>`,
)}`

export const STORE_TITLE = 'App Store and Play screenshots: first directions'
