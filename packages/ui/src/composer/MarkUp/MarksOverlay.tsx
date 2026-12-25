import type { KeyboardEvent, PointerEvent } from 'react'

import { HALO_WIDTH, headOf, LINE_WIDTH, type Mark, MARK_HALO, MARK_INK, MARK_ON_INK, PIN_RADIUS, pinNumber, unitOf } from './marks'

/*
 * The marks drawn over an image, as SVG in the image's own pixels: so a mark
 * is the same size to the image in the editor, in a thumbnail and in the
 * pixels it is sent in (`drawMarks`). It sits over the image and takes no
 * pointer unless it is given `onPress`, when each mark can be pressed.
 */

export interface MarksOverlayProps {
  marks: ReadonlyArray<Mark>
  /** The image's size in pixels: what the marks are drawn against. */
  width: number
  height: number
  /** The mark that is chosen, drawn with a dashed ring round it. */
  selected?: string | null
  /** A mark was pressed: for the editor, which chooses it. Without it, the marks take no pointer. */
  onPress?: (id: string, event: PointerEvent<SVGElement>) => void
  /**
   * With `onPress`, the marks can be reached with the keyboard too: each is a button named by this, which takes the focus
   * (and so is chosen) and is pressed by Enter or Space (`onPress`'s own, for the keyboard, is `onActivate`).
   */
  labelOf?: (mark: Mark) => string
  onFocusMark?: (id: string) => void
  onActivate?: (id: string) => void
  /** What one unit of a mark's size is in the image's pixels, where it isn't drawn at the image's own size, as in a thumbnail. */
  unit?: number
  className?: string
}

export function MarksOverlay({
  marks,
  width,
  height,
  selected = null,
  onPress,
  labelOf,
  onFocusMark,
  onActivate,
  unit: sized,
  className,
}: MarksOverlayProps) {
  const unit = sized ?? unitOf(width, height)
  const press = (id: string) => (onPress === undefined ? undefined : (event: PointerEvent<SVGElement>) => onPress(id, event))
  const hit = onPress === undefined ? 'none' : undefined
  /** What makes a mark a button for the keyboard: where the marks can be pressed and named. */
  const reach = (mark: Mark) =>
    onPress === undefined || labelOf === undefined
      ? {}
      : {
          'data-id': mark.id,
          role: 'button',
          tabIndex: 0,
          'aria-label': labelOf(mark),
          'aria-pressed': mark.id === selected,
          onFocus: () => onFocusMark?.(mark.id),
          onKeyDown: (event: KeyboardEvent<SVGElement>) => {
            if (event.target !== event.currentTarget || (event.key !== 'Enter' && event.key !== ' ')) return
            event.preventDefault()
            onActivate?.(mark.id)
          },
        }
  return (
    <svg
      className={className}
      viewBox={`0 0 ${width} ${height}`}
      preserveAspectRatio="xMidYMid slice"
      aria-hidden={labelOf === undefined || onPress === undefined ? 'true' : undefined}
      strokeLinejoin="round"
      strokeLinecap="round"
    >
      {marks.map((mark) => {
        const chosen = mark.id === selected
        if (mark.kind === 'box') {
          const [x, y, w, h] = [mark.x * width, mark.y * height, mark.width * width, mark.height * height]
          return (
            <g key={mark.id} data-mark="box" data-selected={chosen || undefined} onPointerDown={press(mark.id)} {...reach(mark)}>
              <rect x={x} y={y} width={w} height={h} fill="none" stroke={MARK_HALO} strokeWidth={HALO_WIDTH * unit} />
              <rect x={x} y={y} width={w} height={h} fill="none" stroke={MARK_INK} strokeWidth={LINE_WIDTH * unit} />
              {/* a wider line to take the pointer, so a thin edge is easy to press */}
              <rect
                x={x}
                y={y}
                width={w}
                height={h}
                fill="none"
                stroke="transparent"
                strokeWidth={14 * unit}
                pointerEvents={hit ?? 'stroke'}
              />
              {chosen && <Ring x={x - 8 * unit} y={y - 8 * unit} width={w + 16 * unit} height={h + 16 * unit} unit={unit} />}
            </g>
          )
        }
        if (mark.kind === 'arrow') {
          const tail = { x: mark.x * width, y: mark.y * height }
          const head = { x: mark.toX * width, y: mark.toY * height }
          const corners = headOf(tail, head, unit)
          const points = corners.map((corner) => `${corner.x},${corner.y}`).join(' ')
          return (
            <g key={mark.id} data-mark="arrow" data-selected={chosen || undefined} onPointerDown={press(mark.id)} {...reach(mark)}>
              {[
                [MARK_HALO, HALO_WIDTH],
                [MARK_INK, LINE_WIDTH],
              ].map(([colour, line]) => (
                <g key={colour} stroke={colour as string} strokeWidth={(line as number) * unit}>
                  <line x1={tail.x} y1={tail.y} x2={head.x} y2={head.y} />
                  <polygon points={points} fill={colour as string} />
                </g>
              ))}
              <line
                x1={tail.x}
                y1={tail.y}
                x2={head.x}
                y2={head.y}
                stroke="transparent"
                strokeWidth={16 * unit}
                pointerEvents={hit ?? 'stroke'}
              />
              {chosen && (
                <>
                  <Dot x={tail.x} y={tail.y} unit={unit} />
                  <Dot x={head.x} y={head.y} unit={unit} />
                </>
              )}
            </g>
          )
        }
        const [x, y] = [mark.x * width, mark.y * height]
        return (
          <g key={mark.id} data-mark="pin" data-selected={chosen || undefined} onPointerDown={press(mark.id)} {...reach(mark)}>
            {chosen && <Dot x={x} y={y} unit={unit} radius={PIN_RADIUS + 5} />}
            <circle cx={x} cy={y} r={PIN_RADIUS * unit} fill={MARK_INK} stroke={MARK_HALO} strokeWidth={2 * unit} pointerEvents={hit} />
            <text
              x={x}
              y={y + unit * 0.5}
              fill={MARK_ON_INK}
              stroke="none"
              textAnchor="middle"
              dominantBaseline="central"
              fontSize={PIN_RADIUS * 1.15 * unit}
              fontWeight={600}
              fontFamily='system-ui, -apple-system, "Segoe UI", sans-serif'
              pointerEvents="none"
            >
              {pinNumber(marks, mark.id)}
            </text>
          </g>
        )
      })}
    </svg>
  )
}

/** What shows a mark is chosen: a dashed ring in the ink, on its own halo so it reads on any picture. */
function Ring({ x, y, width, height, unit }: { x: number; y: number; width: number; height: number; unit: number }) {
  return (
    <>
      <rect x={x} y={y} width={width} height={height} fill="none" stroke={MARK_HALO} strokeWidth={3 * unit} pointerEvents="none" />
      <rect
        x={x}
        y={y}
        width={width}
        height={height}
        fill="none"
        stroke={MARK_INK}
        strokeWidth={1.5 * unit}
        strokeDasharray={`${5 * unit} ${4 * unit}`}
        pointerEvents="none"
      />
    </>
  )
}

function Dot({ x, y, unit, radius = 7 }: { x: number; y: number; unit: number; radius?: number }) {
  return (
    <>
      <circle cx={x} cy={y} r={radius * unit} fill="none" stroke={MARK_HALO} strokeWidth={3 * unit} pointerEvents="none" />
      <circle
        cx={x}
        cy={y}
        r={radius * unit}
        fill="none"
        stroke={MARK_INK}
        strokeWidth={1.5 * unit}
        strokeDasharray={`${4 * unit} ${3 * unit}`}
        pointerEvents="none"
      />
    </>
  )
}
