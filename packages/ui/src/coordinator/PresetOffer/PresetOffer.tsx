import { useId, useState } from 'react'

import { type Words, words } from '@althar/words'

import { inOrder } from '../../lib/dom/inOrder'
import { Icon } from '../../foundations/Icon/Icon'
import { Button } from '../../primitives/Button/Button'
import { Field, FieldError } from '../../primitives/Field/Field'
import { HoverCard } from '../../primitives/HoverCard/HoverCard'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import { Popover } from '../../primitives/Popover/Popover'
import s from './PresetOffer.module.css'

export type PresetOfferText = Words['kit']['coordinator']['presetOffer']

export const presetOfferText: PresetOfferText = words.kit.coordinator.presetOffer

export interface PresetOfferProps {
  /** The name it offers, in plain words, the person's to change before keeping it. */
  name: string
  /** A built-in preset the parts are but for one thing, said instead of a new one. */
  near?: { readonly preset: string; readonly differs: string }
  /** The name it was kept as: said, with Undo. */
  kept?: string
  /** Keeps it by that name: where it fails, the form stays open and says why, to try another. */
  onKeep: (name: string) => void | Promise<unknown>
  /** Not to be offered again. */
  onDecline: () => void
  onUndo?: () => void
  text?: Partial<PresetOfferText>
}

/** What a failure says, where it says anything. */
const messageOf = (error: unknown) =>
  typeof error === 'object' && error !== null && 'message' in error && typeof error.message === 'string' && error.message !== ''
    ? error.message
    : undefined

/**
 * The offer to keep a task's parts as a preset, on the task's card: a quiet
 * link with an info mark, below the card's own actions, that opens a small
 * form for the name. Where the parts are a built-in preset but for one thing,
 * it says so instead. Kept, it says so, with Undo.
 */
export function PresetOffer({ name, near, kept, onKeep, onDecline, onUndo, text }: PresetOfferProps) {
  const t = { ...presetOfferText, ...text }
  const [open, setOpen] = useState(false)
  const [typed, setTyped] = useState(name)
  // Why the last Keep failed, such as a name another preset has.
  const [refused, setRefused] = useState<string | null>(null)
  const field = useId()
  if (kept !== undefined)
    return (
      <span className={s.offer}>
        <Icon name="check" size={10} />
        <span className={s.words}>{t.kept(kept)}</span>
        {onUndo && <LinkButton onClick={onUndo}>{t.undo}</LinkButton>}
      </span>
    )
  return (
    <span className={s.offer}>
      <Popover
        label={t.label}
        placement="above"
        align="start"
        width={300}
        padded={false}
        open={open}
        onOpenChange={(next) => {
          if (next) {
            setTyped(name)
            setRefused(null)
          }
          setOpen(next)
        }}
        trigger={<LinkButton>{near === undefined ? t.keep : t.nearly(near.preset)}</LinkButton>}
      >
        <form
          className={s.form}
          onSubmit={(event) => {
            event.preventDefault()
            if (near !== undefined) {
              setOpen(false)
              onDecline()
              return
            }
            const kept = onKeep(typed.trim())
            if (kept === undefined) return setOpen(false)
            kept.then(
              () => setOpen(false),
              (error: unknown) => setRefused(messageOf(error) ?? t.failed),
            )
          }}
        >
          {near === undefined ? (
            <>
              <label className={s.label} htmlFor={field}>
                {t.name}
              </label>
              <Field
                id={field}
                value={typed}
                maxLength={40}
                invalid={refused !== null}
                {...(refused === null ? {} : { 'aria-describedby': `${field}-refused` })}
                onChange={(event) => {
                  setTyped(event.target.value)
                  setRefused(null)
                }}
              />
              {refused === null ? <span className={s.text}>{t.what}</span> : <FieldError id={`${field}-refused`}>{refused}</FieldError>}
            </>
          ) : (
            <span className={s.text}>{t.near(near.preset, near.differs)}</span>
          )}
          <span className={s.foot}>
            {near === undefined && (
              <LinkButton
                onClick={() => {
                  setOpen(false)
                  onDecline()
                }}
              >
                {t.decline}
              </LinkButton>
            )}
            <span className={s.grow} />
            <Button size="small" type="submit" disabled={near === undefined && typed.trim() === ''}>
              {near === undefined ? t.save : t.gotIt}
            </Button>
          </span>
        </form>
      </Popover>
      <HoverCard
        width={300}
        placement="above"
        card={
          <span className={s.about}>
            <span>{inOrder(t.parts((term) => <b>{term}</b>))}</span>
            <span>{inOrder(t.presets((term) => <b>{term}</b>))}</span>
          </span>
        }
      >
        {/* Its hover card says what it is: no tooltip of its own, which would close the card as it tried to open. */}
        <IconButton icon="info" label={t.aboutLabel} size="small" tooltip={false} className={s.info} />
      </HoverCard>
    </span>
  )
}
