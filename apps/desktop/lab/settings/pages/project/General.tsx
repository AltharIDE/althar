import { useNavigate } from '@tanstack/react-router'
import { type CSSProperties, type MouseEvent, useEffect, useRef, useState } from 'react'

import { Icon, ProjectInk, ProjectMark } from '@althar/ui/foundations'
import { Field, Segmented, Tooltip } from '@althar/ui/primitives'

import { shortFolder } from '../../../../src/renderer/shared/words/folders'
import { useLook } from '../../state.ts'
import { Quiet, Row, Rows, Section } from '../../system/Page'
import type { BodyProps } from './ProjectBody'
import { BRIGHT, type Ink, inkById, MUTED, WHEEL } from './inks'
import { Pulse } from './Pulse'
import g from './general.module.css'

/*
 * General: what the project is, and where it lives. No heading over its name and colour: they are the page's first
 * thing, and nothing else shows the project back to itself. Its colour is picked from twenty-four inks, each direction
 * its own playful way: the project's own mark in every ink, as tiles to press (A); a poster of the mark on a stage, its
 * inks a strip that spins under it, with a roll of the dice (B); a hero washed in its colour, which a new ink floods
 * from where it was pressed (C).
 */

const inkStyle = (one: Ink | null): CSSProperties | undefined => (one === null ? undefined : ({ '--mark-ink': one.hex } as CSSProperties))

/** The lab's colour of the project, on the page's root, for what takes it up (C's nav). */
export const setLabInk = (hex: string | null) => {
  if (hex === null) document.documentElement.style.removeProperty('--lab-ink')
  else document.documentElement.style.setProperty('--lab-ink', hex)
}

function useIdentity(model: BodyProps['model']) {
  const [draft, setDraft] = useState<string | null>(null)
  // A bright ink is the lab's own: shown here, kept nowhere.
  const [own, setOwn] = useState<Ink | null>(null)
  const [pointed, setPointed] = useState<Ink | null>(null)
  const name = model.name ?? ''
  const kept = (model.ink ?? ProjectInk.Teal) as ProjectInk
  const chosen = own ?? inkById(kept) ?? WHEEL[0]!
  const shown = pointed ?? chosen
  const keep = () => {
    if (draft !== null && draft.trim() !== '' && draft.trim() !== name) model.rename(draft.trim())
    setDraft(null)
  }
  const pick = (one: Ink) => {
    setLabInk(one.hex)
    if (one.kept === null) setOwn(one)
    else {
      setOwn(null)
      model.setInk(one.kept)
    }
  }
  const whose = (one: Ink) => (one.kept === null ? undefined : model.taken[one.kept])
  return { name, draft, setDraft, keep, kept, chosen, shown, pick, point: setPointed, whose }
}
type Identity = ReturnType<typeof useIdentity>

function NameField({ identity, className }: { identity: Identity; className?: string | undefined }) {
  return (
    <Field
      size="large"
      value={identity.draft ?? identity.name}
      onChange={(event) => identity.setDraft(event.target.value)}
      onBlur={identity.keep}
      onKeyDown={(event) => {
        if (event.key === 'Enter') identity.keep()
        if (event.key === 'Escape') identity.setDraft(null)
      }}
      aria-label="Name"
      className={[g.name, className].filter(Boolean).join(' ')}
    />
  )
}

/** What an ink's button says of it: its name, and whose it is where another project has it. */
const labelOf = (one: Ink, identity: Identity) => {
  const whose = identity.whose(one)
  return whose === undefined ? one.name : `${one.name}, ${whose}’s`
}

/* ---- A · Tiles: the project's own mark in every ink ---------------------------------------------------------------- */

function Tiles({ seed, identity }: { seed: string; identity: Identity }) {
  const tile = (one: Ink) => (
    <Tooltip key={one.id} label={labelOf(one, identity)}>
      <button
        type="button"
        role="radio"
        aria-checked={identity.chosen.id === one.id}
        aria-label={one.name}
        className={g.tile}
        data-taken={identity.whose(one) === undefined ? undefined : ''}
        onPointerEnter={() => identity.point(one)}
        onPointerLeave={() => identity.point(null)}
        onFocus={() => identity.point(one)}
        onBlur={() => identity.point(null)}
        onClick={() => identity.pick(one)}
      >
        <ProjectMark seed={seed} ink={identity.kept} size={34} style={inkStyle(one)} className={g.tileMark} />
      </button>
    </Tooltip>
  )
  return (
    <div className={g.tiles}>
      <div className={g.tilesTop}>
        <ProjectMark seed={seed} ink={identity.kept} size={64} style={inkStyle(identity.shown)} className={g.bigMark} />
        <NameField identity={identity} />
      </div>
      <div className={g.tilesPick}>
        <span className={g.label}>
          Colour <b>{identity.shown.name}</b>
        </span>
        <div className={g.tileGrid} role="radiogroup" aria-label="Colour">
          {BRIGHT.map(tile)}
          {MUTED.map(tile)}
        </div>
      </div>
    </div>
  )
}

/* ---- B · Pulse over a strip of inks that turns under it ------------------------------------------------------------ */

const STEP = 36
const ROUND = WHEEL.length
/** The wheel four times over: inks either side of every one, and room for a roll's whole turn and more. */
const COPIES = 4

/**
 * Where the strip stands, by dots from its start: at rest in the second wheel, the one to press. It turns the shorter
 * way to the ink shown, a roll the long way, a whole turn and more, slowing as it lands; once still it steps back into
 * the second wheel unseen.
 */
function useStrip(at: number) {
  const [place, setPlace] = useState(at + ROUND)
  const [was, setWas] = useState(at)
  const [snap, setSnap] = useState(false)
  const [roll, setRoll] = useState<{ readonly land: () => void } | null>(null)
  if (was !== at) {
    setWas(at)
    // With motion reduced it doesn't turn, so it never needs to step back; a roll's place stays where it landed.
    const still = window.matchMedia('(prefers-reduced-motion: reduce)').matches
    const ways = still ? [at + ROUND] : Array.from({ length: COPIES }, (_, copy) => at + copy * ROUND)
    if (roll === null) setPlace(ways.reduce((best, one) => (Math.abs(one - place) < Math.abs(best - place) ? one : best)))
  }
  useEffect(() => {
    if (!snap) return
    const frame = requestAnimationFrame(() => setSnap(false))
    return () => cancelAnimationFrame(frame)
  }, [snap])
  const settle = () => {
    if (roll !== null) {
      setRoll(null)
      roll.land()
    }
    if (place >= ROUND && place < 2 * ROUND) return
    setSnap(true)
    setPlace((place % ROUND) + ROUND)
  }
  /** Turns to an ink the long way, and lands it once still. */
  const spin = (to: number, land: () => void) => {
    const ahead = to + 2 * ROUND - place >= ROUND * 0.75 ? to + 2 * ROUND : to + 3 * ROUND
    setRoll({ land })
    setPlace(ahead)
  }
  return { place, snap, rolling: roll !== null, settle, spin }
}

function Poster({ seed, identity }: { seed: string; identity: Identity }) {
  const at = WHEEL.findIndex((one) => one.id === identity.shown.id)
  const strip = useStrip(at)
  const [landed, setLanded] = useState(0)
  const step = (by: number) =>
    identity.pick(WHEEL[(WHEEL.findIndex((one) => one.id === identity.chosen.id) + by + WHEEL.length) % WHEEL.length]!)
  // A roll: the strip turns a whole way round and more, slowing, and lands on an ink it didn't have.
  const roll = () => {
    if (strip.rolling) return
    const others = WHEEL.filter((one) => one.id !== identity.chosen.id)
    const to = others[Math.floor(Math.random() * others.length)]!
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return identity.pick(to)
    strip.spin(WHEEL.indexOf(to), () => {
      identity.pick(to)
      setLanded((n) => n + 1)
    })
  }
  const dot = (one: Ink, copy: number) =>
    copy === 1 ? (
      <Tooltip key={one.id} label={labelOf(one, identity)}>
        <button
          type="button"
          role="radio"
          aria-checked={identity.chosen.id === one.id}
          aria-label={one.name}
          className={g.spinDot}
          style={{ '--swatch': one.hex } as CSSProperties}
          data-taken={identity.whose(one) === undefined ? undefined : ''}
          onClick={() => identity.pick(one)}
        />
      </Tooltip>
    ) : (
      <button
        key={`${copy}-${one.id}`}
        type="button"
        tabIndex={-1}
        aria-hidden="true"
        className={g.spinDot}
        style={{ '--swatch': one.hex } as CSSProperties}
        onClick={() => identity.pick(one)}
      />
    )
  return (
    <div className={g.poster}>
      <Pulse
        projectId={seed}
        ink={identity.shown}
        kept={identity.kept}
        landed={landed}
        name={(className) => <NameField identity={identity} className={className} />}
      />
      <div className={g.spin}>
        <button type="button" className={g.spinStep} aria-label="The ink before" onClick={() => step(-1)}>
          <Icon name="chevronL" size={12} />
        </button>
        <div className={g.spinWindow}>
          <span className={g.spinNotch} aria-hidden="true" data-landed={landed === 0 ? undefined : landed % 2 === 1 ? 'odd' : 'even'} />
          <div
            className={g.spinTrack}
            role="radiogroup"
            aria-label="Colour"
            data-snap={strip.snap || undefined}
            data-rolling={strip.rolling || undefined}
            style={{ transform: `translateX(${-(strip.place * STEP + STEP / 2)}px)` }}
            onTransitionEnd={(event) => event.target === event.currentTarget && strip.settle()}
          >
            {Array.from({ length: COPIES }, (_, copy) => WHEEL.map((one) => dot(one, copy)))}
          </div>
        </div>
        <button type="button" className={g.spinStep} aria-label="The ink after" onClick={() => step(1)}>
          <Icon name="chevron" size={12} />
        </button>
        <Quiet icon="reload" onClick={roll}>
          Surprise me
        </Quiet>
      </div>
    </div>
  )
}

/* ---- C · Flood: a hero in its colour, which a new ink floods from where it was pressed ----------------------------- */

const wash = (hex: string) => `color-mix(in oklch, ${hex} 17%, var(--paper))`

function Flood({ seed, identity }: { seed: string; identity: Identity }) {
  const hero = useRef<HTMLDivElement>(null)
  const [vibe, setVibe] = useState<'calm' | 'bright'>(identity.chosen.kept === null ? 'bright' : 'calm')
  const [base, setBase] = useState(identity.chosen.hex)
  const [flood, setFlood] = useState<{ key: number; x: number; y: number; r: number; hex: string } | null>(null)
  const pick = (one: Ink, event: MouseEvent<HTMLButtonElement>) => {
    identity.pick(one)
    const box = hero.current?.getBoundingClientRect()
    const from = event.currentTarget.getBoundingClientRect()
    if (box === undefined || window.matchMedia('(prefers-reduced-motion: reduce)').matches) return setBase(one.hex)
    const x = from.left + from.width / 2 - box.left
    const y = from.top + from.height / 2 - box.top
    const r = Math.hypot(Math.max(x, box.width - x), Math.max(y, box.height - y))
    setFlood({ key: Date.now(), x, y, r, hex: one.hex })
  }
  const inks = vibe === 'calm' ? MUTED : BRIGHT
  return (
    <div ref={hero} className={g.hero} style={{ background: wash(base) }}>
      {flood !== null && (
        <span
          key={flood.key}
          className={g.flood}
          style={{ left: flood.x - flood.r, top: flood.y - flood.r, width: flood.r * 2, height: flood.r * 2, background: wash(flood.hex) }}
          onAnimationEnd={() => {
            setBase(flood.hex)
            setFlood(null)
          }}
        />
      )}
      <div className={g.heroTop}>
        <ProjectMark seed={seed} ink={identity.kept} size={72} style={inkStyle(identity.shown)} className={g.heroMark} />
        <div className={g.heroWords}>
          <NameField identity={identity} className={g.heroName} />
          <span className={g.heroInk}>{identity.shown.name}</span>
        </div>
      </div>
      <div className={g.heroPick}>
        <Segmented<'calm' | 'bright'>
          label="Inks"
          value={vibe}
          onChange={setVibe}
          options={[
            { value: 'calm', label: 'Calm' },
            { value: 'bright', label: 'Bright' },
          ]}
        />
        <div className={g.drops} role="radiogroup" aria-label="Colour">
          {inks.map((one) => (
            <Tooltip key={one.id} label={labelOf(one, identity)}>
              <button
                type="button"
                role="radio"
                aria-checked={identity.chosen.id === one.id}
                aria-label={one.name}
                className={g.drop}
                style={{ '--swatch': one.hex } as CSSProperties}
                data-taken={identity.whose(one) === undefined ? undefined : ''}
                onPointerEnter={() => identity.point(one)}
                onPointerLeave={() => identity.point(null)}
                onClick={(event) => pick(one, event)}
              />
            </Tooltip>
          ))}
        </div>
      </div>
    </div>
  )
}

export function General({ model, projectId }: BodyProps) {
  const look = useLook()
  const identity = useIdentity(model)
  const navigate = useNavigate()
  const folders = model.project?.worktrees ?? null
  return (
    <>
      {look === 'a' && <Tiles seed={projectId} identity={identity} />}
      {look === 'b' && <Poster seed={projectId} identity={identity} />}
      {look === 'c' && <Flood seed={projectId} identity={identity} />}
      <Section title="Where it lives">
        <Rows>
          <Row
            name="Kept on"
            tip="The computer that keeps this project: its repositories, the folders its tasks work in, and the accounts its agents use. Its tasks can run on that computer’s workers too."
            line={
              <span className={g.computer}>
                <Icon name="computer" size={13} />
                This Mac
              </span>
            }
            control={<Quiet onClick={() => void navigate({ to: '/settings/$section', params: { section: 'computers' } })}>Computers</Quiet>}
          />
          <Row
            name="Task folders"
            tip="Each task works in a folder of its own here, side by side, and it goes once the task is settled."
            line={<code className={g.path}>{folders === null ? 'Made with its first task' : shortFolder(folders)}</code>}
          />
        </Rows>
      </Section>
    </>
  )
}
