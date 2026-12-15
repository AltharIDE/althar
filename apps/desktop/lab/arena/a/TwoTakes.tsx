import { useEffect, useState } from 'react'

import { Icon } from '@althar/ui/foundations'
import { LiveDot, NextStep, NextSteps, Switch } from '@althar/ui/primitives'
import { ArtifactDrawing, useThreadShell } from '@althar/ui/thread'

import type { Choice } from '../../../src/renderer/shared/models/models'
import { ModelChoice } from '../../../src/renderer/shared/models/ModelChoice'
import { agents, ARENA, ARENA_TITLE, KILN } from '../data'
import { Design } from '../Design'
import { chosenOf, lab, makerOf, other, SIDES, type Side, useLab } from '../state'
import { CHOICE, MODEL, pageOf } from '../takes'
import { numberOf, Who } from '../Who'
import { Record } from './Record'
import a from './TwoTakes.module.css'

/*
 * A: the arena is a question the chat asks with two drawn answers. It is one
 * item in the conversation that asked, all the way through: who draws, both
 * drawing, the two side by side, the one chosen with the other small beside
 * it. Pressed, a take opens beside the chat, as any artifact does, where the
 * two flip in place (Duel).
 */

const openTakes = (shell: ReturnType<typeof useThreadShell>) =>
  shell.openCanvas?.({ canvasId: ARENA, name: 'gift', title: ARENA_TITLE, kind: 'html', version: null })

export function TwoTakes() {
  const s = useLab()
  const shell = useThreadShell()
  const [picks, setPicks] = useState<Readonly<Record<'first' | 'second', Choice>>>({ first: CHOICE.opus, second: CHOICE.sol })
  // Both drawn, they open beside the chat by themselves, as what an agent draws does.
  const compares = s.d === 'a' && s.m === 2
  useEffect(() => {
    if (compares) openTakes(shell)
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- As the moment comes, not as the shell is made again.
  }, [compares])
  const chosen = chosenOf(s)
  return (
    <figure className={a.card} data-moment={s.m} aria-label={ARENA_TITLE}>
      <figcaption className={a.head}>
        <Icon name="boards" size={13} />
        <span className={a.title}>{ARENA_TITLE}</span>
        {s.m === 1 && (
          <span className={a.live}>
            <LiveDot /> Drawing
          </span>
        )}
      </figcaption>
      {s.m === 0 ? (
        <div className={a.brief}>
          <div className={a.makers}>
            {(['first', 'second'] as const).map((which) => (
              <ModelChoice
                key={which}
                owner={which === 'first' ? 'One take' : 'The other'}
                agents={agents}
                projectId={KILN}
                value={picks[which]}
                onChange={(choice) => setPicks((was) => ({ ...was, [which]: choice }))}
                variant="field"
                placement="below"
              />
            ))}
          </div>
          <div className={a.blind}>
            <span id="blind">Hide who drew which until I choose</span>
            <Switch labelledBy="blind" checked={s.hide !== false} onChange={(on) => lab.set({ hide: on ? null : false })} />
          </div>
        </div>
      ) : (
        <div className={a.pair} data-chosen={s.m >= 3 ? chosen : undefined}>
          {SIDES.map((side) => (
            <Take key={side} side={side} />
          ))}
        </div>
      )}
      {s.m === 0 && (
        <NextSteps className={a.foot}>
          <NextStep signal onPress={() => lab.set({ m: 1 })}>
            Start
          </NextStep>
        </NextSteps>
      )}
      {s.m === 2 && (
        <NextSteps className={a.foot}>
          {SIDES.map((side) => (
            <NextStep key={side} signal onPress={() => lab.choose(side)}>
              Choose {s.hide === false ? MODEL[makerOf(s, side)].short : numberOf(side)}
            </NextStep>
          ))}
        </NextSteps>
      )}
      {s.m >= 3 && <Record winner={makerOf(s, chosen)} loser={makerOf(s, other(chosen))} />}
    </figure>
  )
}

function Take({ side }: { side: Side }) {
  const s = useLab()
  const shell = useThreadShell()
  const chosen = s.m >= 3 && chosenOf(s) === side
  return (
    <div className={a.take} data-side={side} data-won={chosen || undefined}>
      {s.m === 1 ? (
        <span className={a.well}>
          <ArtifactDrawing scale="card" />
        </span>
      ) : (
        <button
          type="button"
          className={a.well}
          aria-label={`Open ${numberOf(side)} beside the chat`}
          onClick={() => {
            lab.set({ shown: side })
            openTakes(shell)
          }}
        >
          <Design src={pageOf(makerOf(s, side), 1)} title={`Take ${numberOf(side)}`} fit="screen" still />
        </button>
      )}
      <span className={a.name}>
        <Who s={s} side={side} strong={chosen} />
        {chosen && <Icon name="check" size={13} className={a.check} />}
      </span>
    </div>
  )
}
