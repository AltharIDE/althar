import { CanvasHost as AppCanvasHost, type CanvasHostProps } from '../../../src/renderer/features/canvases/CanvasHost'
import { Duel } from '../a/Duel'
import { ARENA } from '../data'

export * from '../../../src/renderer/features/canvases/CanvasHost'

/** What is open beside a conversation: the round's two takes (A), or the app's own canvas. */
export function CanvasHost(props: CanvasHostProps) {
  return props.open.canvasId === ARENA ? <Duel onClose={props.onClose} /> : <AppCanvasHost {...props} />
}
