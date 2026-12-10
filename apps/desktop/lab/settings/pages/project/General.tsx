import { useNavigate } from '@tanstack/react-router'
import { type CSSProperties, useState } from 'react'

import { Icon, ProjectInk, ProjectMark } from '@althar/ui/foundations'
import { Field, Tooltip } from '@althar/ui/primitives'

import { shortFolder } from '../../../../src/renderer/shared/words/folders'
import { useLook } from '../../state.ts'
import { Quiet, Row, Rows, Section } from '../../system/Page'
import type { BodyProps } from './ProjectBody'
import { BRIGHT, type Ink, inkById, MUTED, WHEEL } from './inks'
import p from './pages.module.css'

/*
 * General: what the project is, and where it lives. No heading over its name and colour: they are the page's first
 * thing. Its colour is picked from twenty-four inks, each look its own way: a grid of the bright over the muted (A), a
 * strip round the wheel (B), a ring round its mark (C). Pointing at an ink shows it on the mark and wherever the
 * project shows, before it is picked.
 */

const markInk = (one: Ink | null): CSSProperties | undefined => (one === null ? undefined : ({ '--mark-ink': one.hex } as CSSProperties))

function useIdentity(model: BodyProps['model']) {
  const [draft, setDraft] = useState<string | null>(null)
  // A bright ink is the lab's own: shown here, kept nowhere.
  const [own, setOwn] = useState<Ink | null>(null)
  const [pointed, setPointed] = useState<Ink | null>(null)
  const name = model.name ?? ''
  const kept = (model.ink ?? ProjectInk.Teal) as ProjectInk
  const chosen = own ?? inkById(kept) ?? null
  const shown = pointed ?? chosen
  const keep = () => {
    if (draft !== null && draft.trim() !== '' && draft.trim() !== name) model.rename(draft.trim())
    setDraft(null)
  }
  const pick = (one: Ink) => {
    if (one.kept === null) setOwn(one)
    else {
      setOwn(null)
      model.setInk(one.kept)
    }
  }
  const whose = (one: Ink) => (one.kept === null ? undefined : model.taken[one.kept])
  return { name, draft, setDraft, keep, kept, chosen, shown, pick, point: setPointed, whose, style: markInk(shown) }
}
type Identity = ReturnType<typeof useIdentity>

function NameField({ id, identity, size = 'large' }: { id: string; identity: Identity; size?: 'large' | 'default' }) {
  return (
    <Field
      id={id}
      size={size}
      value={identity.draft ?? identity.name}
      onChange={(event) => identity.setDraft(event.target.value)}
      onBlur={identity.keep}
      onKeyDown={(event) => {
        if (event.key === 'Enter') identity.keep()
        if (event.key === 'Escape') identity.setDraft(null)
      }}
      aria-label="Name"
      className={p.nameField}
    />
  )
}

/** One ink to pick: its name on hover, whose it is where another project has it. */
function Swatch({ one, identity, className }: { one: Ink; identity: Identity; className: string | undefined }) {
  const whose = identity.whose(one)
  return (
    <Tooltip label={whose === undefined ? one.name : `${one.name}, ${whose}’s`}>
      <button
        type="button"
        role="radio"
        aria-checked={identity.chosen?.id === one.id}
        aria-label={one.name}
        className={className}
        style={{ '--swatch': one.hex } as CSSProperties}
        data-taken={whose === undefined ? undefined : ''}
        onPointerEnter={() => identity.point(one)}
        onPointerLeave={() => identity.point(null)}
        onFocus={() => identity.point(one)}
        onBlur={() => identity.point(null)}
        onClick={() => identity.pick(one)}
      />
    </Tooltip>
  )
}

/** Where the project shows, drawn as it would: its tab, its card on the home, its phone icon. */
function Shows({ seed, identity }: { seed: string; identity: Identity }) {
  const name = identity.draft ?? identity.name
  return (
    <div className={p.shows} aria-label="Where it shows">
      <span className={p.showsTab}>
        <ProjectMark seed={seed} ink={identity.kept} size={16} style={identity.style} />
        {name}
      </span>
      <span className={p.showsCard}>
        <ProjectMark seed={seed} ink={identity.kept} size={28} style={identity.style} />
        <span className={p.showsCardWords}>
          <b>{name}</b>
          <span>3 running · 1 needs you</span>
        </span>
      </span>
      <span className={p.showsPhone}>
        <ProjectMark seed={seed} ink={identity.kept} size={40} style={identity.style} />
      </span>
    </div>
  )
}

/** A · the mark beside its name, the bright inks over the muted, where it shows under them. */
function IdentityPanel({ seed, identity }: { seed: string; identity: Identity }) {
  return (
    <div className={p.identityPanel}>
      <div className={p.identityTop}>
        <ProjectMark seed={seed} ink={identity.kept} size={76} style={identity.style} className={p.bigMark} />
        <div className={p.identityFields}>
          <label className={p.fieldLabel} htmlFor="lab-name">
            Name
          </label>
          <NameField id="lab-name" identity={identity} />
          <span className={p.fieldLabel}>
            Colour <b className={p.inkName}>{identity.shown?.name}</b>
          </span>
          <div className={p.grid} role="radiogroup" aria-label="Colour">
            {[...BRIGHT, ...MUTED].map((one) => (
              <Swatch key={one.id} one={one} identity={identity} className={p.dot} />
            ))}
          </div>
        </div>
      </div>
      <Shows seed={seed} identity={identity} />
    </div>
  )
}

/** B · the name, and the inks as a strip round the wheel. */
function IdentityLedger({ seed, identity }: { seed: string; identity: Identity }) {
  return (
    <Section title="Name and colour">
      <div className={p.ledgerName}>
        <ProjectMark seed={seed} ink={identity.kept} size={40} style={identity.style} />
        <NameField id="lab-name" identity={identity} />
      </div>
      <div className={p.stripWrap}>
        <div className={p.strip} role="radiogroup" aria-label="Colour">
          {WHEEL.map((one) => (
            <Swatch key={one.id} one={one} identity={identity} className={p.chip} />
          ))}
        </div>
        <span className={p.stripName}>{identity.shown?.name}</span>
      </div>
    </Section>
  )
}

/** C · the mark in a ring of its inks, on a wash of the one it has. */
function IdentityRing({ seed, identity }: { seed: string; identity: Identity }) {
  const n = WHEEL.length
  return (
    <div className={p.hero} style={{ '--hero': identity.shown?.hex ?? '#2f6f7a' } as CSSProperties}>
      <div className={p.ring} role="radiogroup" aria-label="Colour">
        <ProjectMark seed={seed} ink={identity.kept} size={84} style={identity.style} className={p.ringMark} />
        {WHEEL.map((one, i) => (
          <span key={one.id} className={p.ringAt} style={{ '--turn': `${(i / n) * 360 - 90}deg` } as CSSProperties}>
            <Swatch one={one} identity={identity} className={p.ringDot} />
          </span>
        ))}
      </div>
      <div className={p.heroWords}>
        <NameField id="lab-name" identity={identity} />
        <span className={p.heroInk}>{identity.shown?.name}</span>
        <Shows seed={seed} identity={identity} />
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
      {look === 'a' && <IdentityPanel seed={projectId} identity={identity} />}
      {look === 'b' && <IdentityLedger seed={projectId} identity={identity} />}
      {look === 'c' && <IdentityRing seed={projectId} identity={identity} />}
      <Section title="Where it lives">
        <Rows>
          <Row
            name="Kept on"
            tip="The computer that keeps this project: its repositories, the folders its tasks work in, and the accounts its agents use. Its tasks can run on that computer’s workers too."
            line={
              <span className={p.computer}>
                <Icon name="computer" size={13} />
                This Mac
              </span>
            }
            control={<Quiet onClick={() => void navigate({ to: '/settings/$section', params: { section: 'computers' } })}>Computers</Quiet>}
          />
          <Row
            name="Task folders"
            tip="Each task works in a folder of its own here, side by side, and it goes once the task is settled."
            line={<code className={p.path}>{folders === null ? 'Made with its first task' : shortFolder(folders)}</code>}
          />
        </Rows>
      </Section>
    </>
  )
}
