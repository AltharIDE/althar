/*
 * An icon as the app has it: a PNG, drawn from its SVG in the browser, as the six on main were rasterised in
 * Chromium. Each is drawn once, at 1024, and its object URL kept for every place the lab shows it.
 */

const drawn = new Map<string, Promise<string>>()

const toPng = async (svg: string, size: number): Promise<string> => {
  const url = URL.createObjectURL(new Blob([svg], { type: 'image/svg+xml' }))
  try {
    const image = new Image()
    image.decoding = 'async'
    image.src = url
    await image.decode()
    const canvas = document.createElement('canvas')
    canvas.width = size
    canvas.height = size
    const ctx = canvas.getContext('2d')
    if (ctx === null) throw new Error('No 2D canvas to draw an icon on')
    ctx.drawImage(image, 0, 0, size, size)
    const blob = await new Promise<Blob | null>((done) => canvas.toBlob(done, 'image/png'))
    if (blob === null) throw new Error('An icon would not encode')
    return URL.createObjectURL(blob)
  } finally {
    URL.revokeObjectURL(url)
  }
}

/** The icon's picture, by its key: drawn the first time it is asked for. */
export const pictureOf = (key: string, draw: () => string, size = 1024): Promise<string> => {
  const kept = drawn.get(`${key}@${size}`)
  if (kept !== undefined) return kept
  const made = toPng(draw(), size)
  drawn.set(`${key}@${size}`, made)
  return made
}
