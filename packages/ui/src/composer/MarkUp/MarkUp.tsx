import { Dialog } from 'radix-ui'
import { type CSSProperties, type KeyboardEvent, type PointerEvent, useEffect, useRef, useState } from 'react'

import { words } from '@althar/words'

import { useModalExit } from '../../lib/motion/leaveBehind'
import { Button } from '../../primitives/Button/Button'
import { Segmented } from '../../primitives/Segmented/Segmented'
import s from './MarkUp.module.css'
import { MarksOverlay } from './MarksOverlay'
import { drawn, KEY_STEP, KEY_STEP_BIG, type Mark, type MarkTool, nudged, pinNumber, pinsOf, placedAt, within } from './marks'

/*
 * An image large, over the composer, for the person to mark: Pin (a numbered
 * dot, with a note typed beside it), Box and Arrow. A mark is drawn as the
 * pointer goes, and pressed, is chosen: its note is typed, or Remove takes it
 * off. Done gives the marks back, in the image's fractions (`Mark`), for the
 * window to keep with the original; Cancel, Escape or nothing else leaves it as it
 * was. Mount it to open it.
 */

export type MarkUpText = typeof words.kit.composer.markUp

export const markUpText: MarkUpText = words.kit.composer.markUp

export interface MarkUpProps {
  /** The image as it was, with no marks: what it is drawn over. */
  src: string
  /** What it is called. */
  name: string
  /** Its size in pixels, where it is known before it loads. */
  size?: { readonly width: number; readonly height: number }
  /** The marks it has, to go on from. */
  marks?: ReadonlyArray<Mark>
  /** Done: the marks as they stand, none where all were removed. */
  onDone: (marks: ReadonlyArray<Mark>) => void
  /** Cancel, Escape: nothing changes. */
  onCancel: () => void
  text?: Partial<MarkUpText>
}

/** What is being dragged out: where it began, and where the pointer is now. */
interface Drag {
  readonly tool: Exclude<MarkTool, 'pin'>
  readonly from: { readonly x: number; readonly y: number }
  readonly to: { readonly x: number; readonly y: number }
}

const dragged = (drag: Drag): Mark =>
  drag.tool === 'box'
    ? {
        id: 'drawing',
        kind: 'box',
        x: Math.min(drag.from.x, drag.to.x),
        y: Math.min(drag.from.y, drag.to.y),
        width: Math.abs(drag.to.x - drag.from.x),
        height: Math.abs(drag.to.y - drag.from.y),
      }
    : { id: 'drawing', kind: 'arrow', x: drag.from.x, y: drag.from.y, toX: drag.to.x, toY: drag.to.y }

const newId = () => globalThis.crypto.randomUUID()

export function MarkUp({ src, name, size: known, marks: given = [], onDone, onCancel, text }: MarkUpProps) {
  const t = { ...markUpText, ...text }
  const [marks, setMarks] = useState<ReadonlyArray<Mark>>(given)
  const [tool, setTool] = useState<MarkTool>('pin')
  const [selected, setSelected] = useState<string | null>(null)
  const [drag, setDrag] = useState<Drag | null>(null)
  const [size, setSize] = useState<{ readonly width: number; readonly height: number } | null>(known ?? null)
  /* a pin just placed or pressed: its note takes the focus */
  const [noting, setNoting] = useState<string | null>(null)
  const stage = useRef<HTMLDivElement>(null)
  const note = useRef<HTMLInputElement>(null)
  /* what had focus when it opened, which gets it back when it closes */
  const [back] = useState(() => (document.activeElement instanceof HTMLElement ? document.activeElement : null))
  const { scrim, box } = useModalExit(() => [{ opacity: 1 }, { opacity: 0 }])

  useEffect(() => {
    if (noting !== null) note.current?.focus()
  }, [noting])

  const pointOf = (event: PointerEvent): { x: number; y: number } => {
    const rect = stage.current?.getBoundingClientRect()
    if (rect === undefined || rect.width === 0 || rect.height === 0) return { x: 0, y: 0 }
    return {
      x: Math.min(1, Math.max(0, (event.clientX - rect.left) / rect.width)),
      y: Math.min(1, Math.max(0, (event.clientY - rect.top) / rect.height)),
    }
  }

  const choose = (id: string) => {
    setSelected(id)
    setNoting(null)
  }
  /* a pin chosen has its note take the focus once the press ends: a press's own focus change comes after it starts */
  const noteOnRelease = useRef<string | null>(null)

  const press = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0 || size === null) return
    const at = pointOf(event)
    if (tool === 'pin') {
      const pin: Mark = { id: newId(), kind: 'pin', x: at.x, y: at.y, note: '' }
      // The press doesn't take the focus from the note it is about to ask for.
      event.preventDefault()
      setMarks((now) => [...now, pin])
      choose(pin.id)
      noteOnRelease.current = pin.id
      return
    }
    event.currentTarget.setPointerCapture(event.pointerId)
    setSelected(null)
    setNoting(null)
    setDrag({ tool, from: at, to: at })
  }

  const move = (event: PointerEvent<HTMLDivElement>) => {
    if (drag === null) return
    const to = pointOf(event)
    setDrag({ ...drag, to })
  }

  const release = () => {
    if (noteOnRelease.current !== null) {
      setNoting(noteOnRelease.current)
      noteOnRelease.current = null
    }
    if (drag === null) return
    const made = within({ ...dragged(drag), id: newId() })
    setDrag(null)
    if (!drawn(made)) return
    setMarks((now) => [...now, made])
    choose(made.id)
  }

  const remove = () => {
    if (selected === null) return
    setMarks((now) => now.filter((mark) => mark.id !== selected))
    setSelected(null)
    setNoting(null)
  }

  /** A mark as the keyboard reaches it: its kind and its number among those of its kind. */
  const labelOf = (mark: Mark) =>
    mark.kind === 'pin'
      ? t.markPin(pinNumber(marks, mark.id))
      : (mark.kind === 'box' ? t.markBox : t.markArrow)(
          marks.filter((one) => one.kind === mark.kind).findIndex((one) => one.id === mark.id) + 1,
        )

  /** Keys on the stage: Enter places the chosen tool's mark in the middle; arrow keys move the mark that is chosen, with Alt they resize it. */
  const keys = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.target instanceof HTMLInputElement || event.defaultPrevented) return
    const onMark = event.target instanceof Element && event.target.closest('[data-mark]') !== null
    if (event.key === 'Enter' && !onMark && event.target === event.currentTarget) {
      event.preventDefault()
      const made = placedAt(tool, newId())
      setMarks((now) => [...now, made])
      setSelected(made.id)
      setNoting(made.kind === 'pin' ? made.id : null)
      return
    }
    const step = event.shiftKey ? KEY_STEP_BIG : KEY_STEP
    const by =
      event.key === 'ArrowLeft'
        ? [-step, 0]
        : event.key === 'ArrowRight'
          ? [step, 0]
          : event.key === 'ArrowUp'
            ? [0, -step]
            : event.key === 'ArrowDown'
              ? [0, step]
              : null
    if (by === null || selected === null) return
    event.preventDefault()
    setMarks((now) => now.map((mark) => (mark.id === selected ? nudged(mark, by[0]!, by[1]!, event.altKey) : mark)))
  }

  const pinned = pinsOf(marks).find((pin) => pin.id === selected)
  const number = pinned === undefined ? 0 : pinNumber(marks, pinned.id)
  const shown = drag === null ? marks : [...marks, dragged(drag)]

  return (
    <Dialog.Root
      open
      onOpenChange={(open) => {
        if (!open) onCancel()
      }}
    >
      <Dialog.Portal>
        <Dialog.Overlay ref={scrim} className={s.overlay} data-fade="" />
        <Dialog.Content
          ref={box}
          data-fade=""
          className={`ch-root ${s.dialog}`}
          aria-describedby={undefined}
          // Its marks are the person's work: a press outside is not Cancel.
          onInteractOutside={(event) => event.preventDefault()}
          onEscapeKeyDown={(event) => {
            // In a note, Escape leaves the note; the marks stay.
            if (event.target === note.current) {
              event.preventDefault()
              note.current?.blur()
            }
          }}
          onKeyDown={(event) => {
            if (event.defaultPrevented || event.target instanceof HTMLInputElement) return
            if (event.key === 'Delete' || event.key === 'Backspace') {
              event.preventDefault()
              remove()
            }
          }}
          onCloseAutoFocus={(event) => {
            event.preventDefault()
            back?.focus()
          }}
        >
          <div className={s.bar}>
            <Dialog.Title className={s.title}>{t.title}</Dialog.Title>
            <Segmented<MarkTool>
              label={t.tools}
              value={tool}
              onChange={setTool}
              options={[
                { value: 'pin', label: t.pin },
                { value: 'box', label: t.box },
                { value: 'arrow', label: t.arrow },
              ]}
            />
            <span className={s.actions}>
              <Button variant="quiet" disabled={selected === null} onClick={remove}>
                {t.remove}
              </Button>
              <Button onClick={onCancel}>{t.cancel}</Button>
              <Button variant="ink" onClick={() => onDone(marks)}>
                {t.done}
              </Button>
            </span>
          </div>
          {/* eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- the image the marks are made on: Enter places one, its marks are buttons, the arrow keys move one */}
          <div
            ref={stage}
            className={s.stage}
            role="img"
            tabIndex={0}
            aria-label={t.stage(name, marks.length)}
            aria-description={t.keys}
            data-tool={tool}
            onKeyDown={keys}
            onPointerDown={press}
            onPointerMove={move}
            onPointerUp={release}
            onPointerCancel={() => {
              noteOnRelease.current = null
              setDrag(null)
            }}
          >
            <img
              className={s.image}
              src={src}
              alt=""
              draggable={false}
              onLoad={(event) => {
                const { naturalWidth, naturalHeight } = event.currentTarget
                if (naturalWidth > 0) setSize({ width: naturalWidth, height: naturalHeight })
              }}
            />
            {size !== null && (
              <MarksOverlay
                className={s.marks}
                marks={shown}
                width={size.width}
                height={size.height}
                selected={selected}
                labelOf={labelOf}
                onFocusMark={(id) => {
                  setSelected(id)
                  setNoting(null)
                }}
                onActivate={(id) => {
                  setSelected(id)
                  setNoting(marks.find((mark) => mark.id === id)?.kind === 'pin' ? id : null)
                }}
                onPress={(id, event) => {
                  // A mark pressed is chosen; it doesn't start another.
                  event.stopPropagation()
                  event.preventDefault()
                  choose(id)
                  noteOnRelease.current = marks.find((mark) => mark.id === id)?.kind === 'pin' ? id : null
                }}
              />
            )}
            {pinned !== undefined && (
              <input
                ref={note}
                key={pinned.id}
                className={s.note}
                data-flip={pinned.x > 0.6 ? '' : undefined}
                style={{ '--x': pinned.x, '--y': pinned.y } as CSSProperties}
                value={pinned.note}
                maxLength={400}
                placeholder={t.notePlaceholder}
                aria-label={t.note(number)}
                onPointerDown={(event) => event.stopPropagation()}
                onChange={(event) => {
                  const value = event.target.value
                  setMarks((now) => now.map((mark) => (mark.id === pinned.id && mark.kind === 'pin' ? { ...mark, note: value } : mark)))
                }}
                onKeyDown={(event) => {
                  if (event.key === 'Enter') {
                    event.preventDefault()
                    event.currentTarget.blur()
                  }
                }}
              />
            )}
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  )
}
