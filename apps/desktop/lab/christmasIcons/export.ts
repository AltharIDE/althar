import { cranberry, nightKnit, snowKnit, spruce } from './draw/knits'

/* The knitted set's new icons, as files: each SVG with its ids unscoped, as the shipped ones have them, and a 512 PNG drawn from it in Chromium. */
const ICONS: Record<string, () => string> = { 'first-snow': snowKnit, 'silent-night': nightKnit, cranberry, spruce }

const png = async (svg: string, size: number): Promise<string> => {
  const url = URL.createObjectURL(new Blob([svg], { type: 'image/svg+xml' }))
  const image = new Image()
  image.src = url
  await image.decode()
  const canvas = document.createElement('canvas')
  canvas.width = size
  canvas.height = size
  canvas.getContext('2d')!.drawImage(image, 0, 0, size, size)
  URL.revokeObjectURL(url)
  return canvas.toDataURL('image/png').slice('data:image/png;base64,'.length)
}

const out: Record<string, { svg: string; png: string }> = {}
for (const [id, draw] of Object.entries(ICONS)) {
  const drawn = draw()
  const q = /id="(x[0-9a-z]+)-body"/.exec(drawn)![1]!
  const svg = drawn.replaceAll(`id="${q}-`, 'id="').replaceAll(`#${q}-`, '#')
  out[id] = { svg, png: await png(svg, 512) }
}
;(window as unknown as { icons: typeof out }).icons = out
document.body.dataset.ready = ''
