/** A part of a picture, in its own pixels. */
interface Area {
  readonly x: number
  readonly y: number
  readonly width: number
  readonly height: number
}

/** What can be read off a painted page or frame. */
type Picture = HTMLCanvasElement | ImageBitmap | OffscreenCanvas | null | undefined

const dataOf = (picture: Picture, { x, y, width, height }: Area): Uint8ClampedArray => {
  if (picture === null || picture === undefined) throw new Error('Nothing was painted')
  const context = (picture as HTMLCanvasElement).getContext('2d')
  if (context === null) throw new Error('It has no pixels')
  return context.getImageData(x, y, width, height).data
}

/** One pixel's colour, as `#rrggbb`, or with its opacity where it isn't solid. */
export const colourAt = (picture: Picture, x: number, y: number): string => {
  const [r = 0, g = 0, b = 0, a = 0] = dataOf(picture, { x, y, width: 1, height: 1 })
  const hex = [r, g, b].map((one) => one.toString(16).padStart(2, '0')).join('')
  return `#${hex}${a === 255 ? '' : a.toString(16).padStart(2, '0')}`
}

/** How many pixels of a part aren't paper: words and lines on it. */
export const inkIn = (picture: Picture, area: Area): number => {
  const data = dataOf(picture, area)
  let ink = 0
  for (let at = 0; at < data.length; at += 4)
    if ((data[at + 3] ?? 0) > 0 && Math.min(data[at]!, data[at + 1]!, data[at + 2]!) < 200) ink += 1
  return ink
}

/** A picture's size. */
export const sizeOf = (picture: { readonly width: number; readonly height: number } | null | undefined) =>
  picture === null || picture === undefined ? null : { width: picture.width, height: picture.height }
