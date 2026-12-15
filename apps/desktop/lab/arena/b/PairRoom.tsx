import { useEffect, useState } from 'react'

import { Button, IconButton, LiveDot, Segmented } from '@althar/ui/primitives'
import { ArtifactDrawing, ArtifactHead } from '@althar/ui/thread'

import { DraftComposer } from '../../../src/renderer/shared/composer/DraftComposer'
import { setDraftText } from '../../../src/renderer/shared/composer/drafts'
import type { Choice } from '../../../src/renderer/shared/models/models'
import { ModelChoice } from '../../../src/renderer/shared/models/ModelChoice'
import { agents, ARENA_TITLE, BOOKING, GIFT, KILN } from '../data'
import { Design } from '../Design'
import { isTyping } from '../keys'
import { NOTES } from '../said'
import { lab, makerOf, SIDES, type Side, type Size, useLab } from '../state'
import { BRIEF, CHOICE, NOTE, pageOf } from '../takes'
import { said, Who } from '../Who'
import b from './PairRoom.module.css'

/*
 * B: the arena is a room with two artifacts in it. Each is an artifact as
 * any other, with a chat and versions of its own; the room holds the two side
 * by side, scrolling as one, with one composer across them that speaks to
 * both, or to one. Choosing one leaves it alone in its own room, and the
 * second take is only ever another artifact: taken off, the first is an
 * ordinary new artifact.
 */

const DRAFT = 'lab:pair'

/** The pair's room; each moment opens with nothing said in it yet. */
export function PairRoom({ onBack }: { onBack: () => void }) {
  return <Room key={useLab().m} onBack={onBack} />
}

function Room({ onBack }: { onBack: () => void }) {
  const s = useLab()
  const [sent, setSent] = useState<ReadonlyArray<{ readonly to: Side | 'both'; readonly words: string }>>([])
  const brief = s.m === 0
  // The brief waits in the composer as the room opens.
  useEffect(() => setDraftText(DRAFT, brief ? BRIEF : ''), [brief])
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (isTyping(event) || event.metaKey || event.ctrlKey) return
      const to = event.key === '1' ? 'one' : event.key === '2' ? 'two' : event.key === '3' ? 'both' : null
      if (to !== null) lab.set({ to })
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])
  const shown = s.second ? SIDES : (['one'] as const)
  return (
    <div className={b.room}>
      <ArtifactHead
        current={GIFT}
        title={ARENA_TITLE}
        artifacts={[
          { id: GIFT, title: ARENA_TITLE, drawing: s.m < 2 },
          { id: BOOKING, title: 'Booking page' },
        ]}
        onPick={() => {}}
        onBack={onBack}
        end={
          s.m === 2 && (
            <Segmented<Size>
              label="Size"
              value={s.size}
              onChange={(size) => lab.set({ size })}
              options={[
                { value: 'desktop', label: 'Desktop', icon: 'viewport', tooltip: { label: 'Desktop' } },
                { value: 'phone', label: 'Phone', icon: 'phone', tooltip: { label: 'Phone' } },
              ]}
            />
          )
        }
      />
      <div className={b.takes}>
        {shown.map((side) => (
          <Half key={side} side={side} sent={sent.filter((one) => one.to === 'both' || one.to === side).map((one) => one.words)} />
        ))}
        {brief && !s.second && (
          <button type="button" className={b.more} onClick={() => lab.set({ second: true })}>
            Another take
          </button>
        )}
      </div>
      <div className={b.foot}>
        <DraftComposer
          key={brief ? 'brief' : 'both'}
          draft={DRAFT}
          placeholder={s.to === 'both' ? 'Tell both' : `Tell ${said(s, s.to)}`}
          picker={
            s.second && (
              <Segmented<Side | 'both'>
                label="To"
                value={s.to}
                onChange={(to) => lab.set({ to })}
                options={[
                  { value: 'both', label: 'Both' },
                  { value: 'one', label: said(s, 'one') },
                  { value: 'two', label: said(s, 'two') },
                ]}
              />
            )
          }
          onSubmit={(words) => {
            if (words.trim() === '') return
            if (brief) return lab.set({ m: 1 })
            setSent((was) => [...was, { to: s.to, words }])
            setDraftText(DRAFT, '')
          }}
        />
      </div>
    </div>
  )
}

/** One of the two artifacts: who draws it, the design, and the last of its own chat. */
function Half({ side, sent }: { side: Side; sent: ReadonlyArray<string> }) {
  const s = useLab()
  const maker = makerOf(s, side)
  const [pick, setPick] = useState<Choice>(CHOICE[maker])
  const spoken = s.to === 'both' || s.to === side
  return (
    <section className={b.half} data-spoken={spoken || undefined} aria-label={said(s, side)}>
      {s.m > 0 && (
        <header className={b.head}>
          <Who s={s} side={side} strong />
          {(s.m === 1 || sent.length > 0) && (
            <span className={b.live}>
              <LiveDot /> Drawing
            </span>
          )}
          <span className={b.grow} />
          {s.m === 2 && (
            <Button size="small" variant="signal" onClick={() => lab.choose(side)}>
              Choose {said(s, side)}
            </Button>
          )}
        </header>
      )}
      <div className={b.canvas} data-moment={s.m}>
        {s.m === 0 ? (
          <div className={b.plate}>
            <span className={b.blank} aria-hidden="true">
              <ArtifactDrawing scale="card" still />
            </span>
            <ModelChoice
              owner={side === 'one' ? 'One take' : 'The other'}
              agents={agents}
              projectId={KILN}
              value={pick}
              onChange={setPick}
              variant="field"
              placement="below"
            />
            {side === 'two' && (
              <span className={b.off}>
                <IconButton
                  icon="close"
                  label="Take off this take"
                  size="small"
                  tooltipAlign="end"
                  onClick={() => lab.set({ second: false })}
                />
              </span>
            )}
          </div>
        ) : s.m === 1 ? (
          <div className={b.plate}>
            <ArtifactDrawing scale="card" />
          </div>
        ) : (
          <Design src={pageOf(maker, 2)} title={said(s, side)} size={s.size} scroll="pair" />
        )}
      </div>
      {s.m > 0 && (
        <div className={b.chat}>
          {(sent.length > 0 ? sent.slice(-1) : [s.m === 1 ? BRIEF : NOTE]).map((words) => (
            <p key={words} className={b.you}>
              <span>{words}</span>
            </p>
          ))}
          {s.m === 2 && sent.length === 0 && <p className={b.says}>{NOTES[maker].v2Said}</p>}
        </div>
      )}
    </section>
  )
}
