import type { CSSProperties } from 'react'

import { Button } from '../../primitives/Button/Button'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { Menu, MenuGroup, MenuItem, MenuSegments, MenuSeparator } from '../../primitives/Menu/Menu'
import { Popover } from '../../primitives/Popover/Popover'
import s from './Canvas.module.css'

/*
 * One board of a canvas of boards, downloaded on its own (ADR-104): a small
 * button at the end of the board's name, over the board and never on it, so
 * pointing at the board and moving around go on as they did. It shows on
 * the board under the pointer. Its menu chooses the format, which it keeps
 * for the next board, and each size downloads at once, at exactly the
 * pixels it says: the board's own, or twice or three times them. A PDF and
 * an SVG are the board's own size. The press opens where to save it at
 * once; drawing goes on after, the button busy meanwhile. A download that
 * failed says why, with Try again.
 */

export type BoardDownloadFormat = 'png' | 'jpg' | 'pdf' | 'svg'

export interface BoardDownloadSize {
  readonly scale: number
  readonly width: number
  readonly height: number
  /** Too large to draw at. */
  readonly disabled?: boolean
}

export interface BoardDownloadText {
  label: (board: string) => string
  busy: string
  failed: string
  again: string
  format: string
  size: string
  own: string
  scale: (scale: number) => string
  pixels: (width: number, height: number) => string
  formats: Record<BoardDownloadFormat, string>
  whole: Record<'pdf' | 'svg', string>
}

export const boardDownloadText: BoardDownloadText = {
  label: (board) => `Download ${board}`,
  busy: 'Downloading…',
  failed: 'Couldn’t download it',
  again: 'Try again',
  format: 'Format',
  size: 'Size',
  own: 'Its own size',
  scale: (scale) => `${scale}×`,
  pixels: (width, height) => `${width} × ${height}`,
  formats: { png: 'PNG', jpg: 'JPG', pdf: 'PDF', svg: 'SVG' },
  whole: { pdf: 'PDF, at its own size', svg: 'Its SVG, as drawn' },
}

export interface BoardDownloadProps {
  /** The board's name, which the button is named by. */
  board: string
  formats: ReadonlyArray<BoardDownloadFormat>
  /** The format chosen, kept from board to board. */
  format: BoardDownloadFormat
  onFormat: (format: BoardDownloadFormat) => void
  /** The sizes a PNG or a JPG draws at, its own first. */
  sizes: ReadonlyArray<BoardDownloadSize>
  /** The board's own size, which a PDF and an SVG are. */
  width: number
  height: number
  onDownload: (format: BoardDownloadFormat, scale: number) => void
  /** Drawing it, after its place to save was chosen. */
  busy?: boolean
  /** Why the last download failed, with Try again; null where none did. */
  failed?: string | null
  onRetry?: () => void
  onDismiss?: () => void
  open?: boolean
  onOpenChange?: (open: boolean) => void
  /** Where it goes, in the controls' layer. */
  style?: CSSProperties
  text?: Partial<BoardDownloadText>
}

export function BoardDownload({
  board,
  formats,
  format,
  onFormat,
  sizes,
  width,
  height,
  onDownload,
  busy = false,
  failed = null,
  onRetry,
  onDismiss,
  open,
  onOpenChange,
  style,
  text,
}: BoardDownloadProps) {
  const t = { ...boardDownloadText, ...text }
  const label = t.label(board)
  const chosen = formats.includes(format) ? format : (formats[0] ?? 'png')
  let inside
  if (busy) inside = <IconButton icon="download" label={t.busy} size="small" tooltip="below" tooltipAlign="end" busy />
  else if (failed !== null)
    inside = (
      <Popover
        label={t.failed}
        trigger={<IconButton icon="problem" label={t.failed} size="small" tone="danger" tooltip="below" tooltipAlign="end" />}
        defaultOpen
        onOpenChange={(now) => {
          if (!now) onDismiss?.()
        }}
        align="end"
      >
        <div className={s.boardDownloadFailed}>
          <p>{failed}</p>
          {/* oxlint-disable-next-line althar/press-at-once -- its result is the system's save dialog, which opens at once; the answer only says why a download failed */}
          <Button size="small" onClick={onRetry}>
            {t.again}
          </Button>
        </div>
      </Popover>
    )
  else
    inside = (
      <Menu
        label={label}
        trigger={<IconButton icon="download" label={label} size="small" tooltip="below" tooltipAlign="end" />}
        align="end"
        width={232}
        {...(open === undefined ? {} : { open })}
        {...(onOpenChange === undefined ? {} : { onOpenChange })}
      >
        {formats.length > 1 && (
          <>
            <MenuSegments
              label={t.format}
              value={chosen}
              onChange={(value) => onFormat(value as BoardDownloadFormat)}
              options={formats.map((one) => ({ value: one, label: t.formats[one] }))}
            />
            <MenuSeparator />
          </>
        )}
        {chosen === 'pdf' || chosen === 'svg' ? (
          // oxlint-disable-next-line althar/press-at-once -- its result is the system's save dialog, which opens at once; the answer only says why a download failed
          <MenuItem hint={t.pixels(width, height)} onSelect={() => onDownload(chosen, 1)}>
            {t.whole[chosen]}
          </MenuItem>
        ) : (
          <MenuGroup label={t.size}>
            {sizes.map((size) => (
              <MenuItem
                key={size.scale}
                hint={t.pixels(size.width, size.height)}
                {...(size.disabled === true ? { disabled: true } : {})}
                // oxlint-disable-next-line althar/press-at-once -- its result is the system's save dialog, which opens at once; the answer only says why a download failed
                onSelect={() => onDownload(chosen, size.scale)}
              >
                {size.scale === 1 ? `${t.scale(1)} · ${t.own}` : t.scale(size.scale)}
              </MenuItem>
            ))}
          </MenuGroup>
        )}
      </Menu>
    )
  return (
    <div className={s.boardDownload} style={style}>
      {inside}
    </div>
  )
}
