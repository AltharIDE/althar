/*
 * One board of a canvas of boards, downloaded on its own (ADR-104): the
 * formats it saves as and the sizes it draws at. The ground offers them on
 * the board under the pointer; the main process checks what it is asked
 * against the same, and draws it at exactly those pixels.
 */

/** A drawing (PNG, JPG) at a size; a PDF at the board's own; an SVG board's own file, as it is. */
export type BoardFormat = 'png' | 'jpg' | 'pdf' | 'svg'

/** How many of the file's pixels to each of the board's: its own size, or twice or three times it, as a phone's screen is. */
export const BOARD_SCALES = [1, 2, 3] as const
export type BoardScale = (typeof BOARD_SCALES)[number]

/** The most a drawing can be on a side, and in all: what the drawing window's surface holds. */
export const BOARD_MOST = { side: 16_384, pixels: 120_000_000 } as const

/** What a board downloads as: an SVG board as its own file too. */
export const boardFormats = (file: string): ReadonlyArray<BoardFormat> =>
  /\.svg$/i.test(file) ? ['png', 'jpg', 'pdf', 'svg'] : ['png', 'jpg', 'pdf']

/** Whether a format is drawn at a size: a PDF and an SVG keep the board's own. */
export const sized = (format: BoardFormat): boolean => format === 'png' || format === 'jpg'

/** The pixels a board is drawn at, at a scale. */
export const pixelsOf = (board: { readonly width: number; readonly height: number }, scale: number) => ({
  width: Math.round(board.width * scale),
  height: Math.round(board.height * scale),
})

/** Whether a board can be drawn at a scale. */
export const drawsAt = (board: { readonly width: number; readonly height: number }, scale: number): boolean => {
  const { width, height } = pixelsOf(board, scale)
  return width >= 1 && height >= 1 && width <= BOARD_MOST.side && height <= BOARD_MOST.side && width * height <= BOARD_MOST.pixels
}

/** The file's name: the board's, with its scale where it is drawn larger, as designers name them (`Home@3x`). */
export const boardFileName = (name: string, format: BoardFormat, scale: number): string =>
  sized(format) && scale !== 1 ? `${name}@${scale}x` : name
