import { type ComponentProps, type ReactNode, type Ref, useEffect, useState } from 'react'

import {
  BoardCard as KitBoardCard,
  CanvasLine as KitCanvasLine,
  type CanvasLineProps,
  CanvasPagePlace as KitCanvasPagePlace,
  CanvasPanel as KitCanvasPanel,
  Field,
  IconButton,
  LiveDot,
} from '../../../../packages/ui/src/index.ts'
import { ArtifactInThread } from './cards/ArtifactInThread'
import { ArtifactOnBoard } from './cards/OnBoard'
import { CANVAS, nowOf, TITLE } from './data'
import { Boards } from './looks/Frames'
import { lab, useLab } from './state'
import w from './wrapped.module.css'

/*
 * The two kit components the lab speaks through. The thread's canvas line:
 * the artifact's own item draws as the direction has it, in a thread that
 * started it; in its room's chat, and for any other canvas, it is the kit's.
 * And the canvas's place, where the app lays a view of its own over the
 * window: in the browser, the lab draws the artifact's boards there itself.
 */

export function CanvasLine(props: CanvasLineProps) {
  const s = useLab()
  if (props.canvas.canvasId !== CANVAS || s.where === 'room') return <KitCanvasLine {...props} />
  return <ArtifactInThread version={props.canvas.version} />
}

export function CanvasPagePlace({
  ref,
  canvas,
  children,
}: {
  ref?: Ref<HTMLDivElement>
  canvas: string
  still?: string | null
  onStill?: () => void
  children?: ReactNode
}) {
  const s = useLab()
  const now = nowOf(s)
  if (canvas === '') return <KitCanvasPagePlace canvas={canvas}>{children}</KitCanvasPagePlace>
  // Beside a conversation: a field on the canvas itself, to tell its chat what to change from here.
  const asking = s.where !== 'room'
  return (
    <div ref={ref} className={w.page} data-canvas-page={canvas}>
      <div className={w.ground}>
        <Boards written={now.written} pick={now.pick} focus={s.beside} />
      </div>
      {/* Beside a conversation, the field's own exchange says it is drawing the next; in the room, a pill on the canvas. */}
      {now.drawing && now.version > 0 && !asking && (
        <span className={w.redrawing}>
          <LiveDot />
          Its chat is drawing v{now.version + 1}
        </span>
      )}
      {asking && <AskIt />}
      {children}
    </div>
  )
}

/** B: what to change, said on the canvas beside the conversation, to the artifact's own chat. */
function AskIt() {
  const s = useLab()
  const now = nowOf(s)
  const [words, setWords] = useState('')
  const send = () => {
    if (words.trim() === '') return
    lab.set({ sent: words.trim() })
    setWords('')
  }
  return (
    <div className={w.ask}>
      {now.you !== null && (
        <div className={w.exchange}>
          <p className={w.you}>{now.you}</p>
          {now.said !== null && <p className={w.said}>{now.said}</p>}
        </div>
      )}
      <form
        className={w.askRow}
        onSubmit={(event) => {
          event.preventDefault()
          send()
        }}
      >
        <Field
          className={w.askField}
          value={words}
          onChange={(event) => setWords(event.target.value)}
          placeholder="Tell it what to change"
          aria-label="Tell it what to change"
        />
        <IconButton icon="up" label="Send to its chat" size="small" onClick={send} />
      </form>
    </div>
  )
}

/** What closes the canvas beside the conversation: a new direction or moment starts without it. */
export const beside: { close: (() => void) | null } = { close: null }

/**
 * The canvas's panel: beside a conversation, the app has the canvas's own view draw its chip (its name, Open, close); in the
 * browser there is no such view, so the panel draws the kit's chip itself, and its Open goes to the artifact's room.
 */
export function CanvasPanel(props: ComponentProps<typeof KitCanvasPanel>) {
  const { onClose } = props
  useEffect(() => {
    beside.close = onClose
    return () => {
      if (beside.close === onClose) beside.close = null
    }
  }, [onClose])
  const chip = props.chip === undefined ? undefined : { onOpen: () => lab.set({ where: 'room' }), drawnByView: false }
  return <KitCanvasPanel {...props} {...(chip === undefined ? {} : { chip })} />
}

/** The board's card: the artifact's chat's, as the bar's card has it; every other task's, the kit's. */
export function BoardCard(props: ComponentProps<typeof KitBoardCard>) {
  const s = useLab()
  if (props.title !== TITLE || s.where !== 'board') return <KitBoardCard {...props} />
  return <ArtifactOnBoard props={props} />
}
