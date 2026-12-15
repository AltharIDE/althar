import { useSyncExternalStore } from 'react'

import { WinnerPage } from './b/WinnerPage'
import { PartTakes } from './d/PartTakes'
import { BOOKING } from './data'
import { Design } from './Design'
import { canvasShown } from './shown'
import { useLab } from './state'
import { bookingOf } from './takes'

/** A page canvas in its room: the round's winner with the other beside it (B), the booking page with two takes on its part (D). */
export function CanvasPage({ canvas }: { canvas: string }) {
  const s = useLab()
  const version = useSyncExternalStore(canvasShown.subscribe, () => canvasShown.get(canvas))
  if (canvas !== BOOKING) return <WinnerPage version={version ?? 1} />
  return s.d === 'd' ? <PartTakes version={version} /> : <Design src={bookingOf('now')} title="Booking page" />
}
