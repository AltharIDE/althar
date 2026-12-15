import { useEffect } from 'react'

import { Button, IconButton, Segmented } from '@althar/ui/primitives'

import { Design } from '../Design'
import { chosenOf, hidden, lab, makerOf, SIDES, type Size, useLab } from '../state'
import { pageOf } from '../takes'
import { numberOf, said, Who } from '../Who'
import { isTyping } from '../keys'
import a from './Duel.module.css'

/*
 * The takes beside the chat, where an artifact opens: one at a time at full
 * width, flipped in the same place and at the same scroll (1 and 2), or both.
 * Both are drawn all along, so a flip is one frame.
 */
export function Duel({ onClose }: { onClose: () => void }) {
  const s = useLab()
  const picked = s.m >= 3
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (isTyping(event)) return
      const shown = event.key === '1' ? 'one' : event.key === '2' ? 'two' : event.key === '3' ? 'both' : null
      if (shown !== null) lab.set({ shown })
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])
  // Before both are drawn, and once the work has gone on, there is nothing to compare here.
  const over = s.d !== 'a' || s.m < 2 || s.m > 3
  useEffect(() => {
    if (over) onClose()
  }, [over, onClose])
  const names = hidden(s)
  const now = s.shown
  return (
    <aside className={a.duel} aria-label="The two takes">
      <div className={a.bar}>
        <Segmented
          label="Take"
          value={now}
          onChange={(shown) => lab.set({ shown })}
          options={[
            { value: 'one', label: names ? '1' : said(s, 'one'), ...(names ? {} : { kbd: '1' }) },
            { value: 'two', label: names ? '2' : said(s, 'two'), ...(names ? {} : { kbd: '2' }) },
            { value: 'both', label: 'Both', kbd: '3' },
          ]}
        />
        <span className={a.grow} />
        <Segmented<Size>
          label="Size"
          value={s.size}
          onChange={(size) => lab.set({ size })}
          options={[
            { value: 'desktop', label: 'Desktop', icon: 'viewport', tooltip: { label: 'Desktop' } },
            { value: 'phone', label: 'Phone', icon: 'phone', tooltip: { label: 'Phone' } },
          ]}
        />
        {!picked && now !== 'both' && (
          <Button size="small" variant="signal" onClick={() => lab.choose(now)}>
            Choose {said(s, now)}
          </Button>
        )}
        <IconButton icon="close" label="Close" size="small" tooltipAlign="end" onClick={onClose} />
      </div>
      <div className={a.ground} data-both={now === 'both' || undefined} data-size={s.size}>
        {SIDES.map((side) => (
          <div key={side} className={a.take} data-on={now === 'both' || now === side || undefined} inert={now !== 'both' && now !== side}>
            {now === 'both' && (
              <span className={a.name}>
                <Who s={s} side={side} strong={picked && chosenOf(s) === side} />
                {!picked && (
                  <Button size="small" variant="signal" onClick={() => lab.choose(side)}>
                    Choose {said(s, side)}
                  </Button>
                )}
              </span>
            )}
            <span className={a.page}>
              <Design src={pageOf(makerOf(s, side), 1)} title={`Take ${numberOf(side)}`} size={s.size} scroll="duel" />
            </span>
          </div>
        ))}
      </div>
    </aside>
  )
}
