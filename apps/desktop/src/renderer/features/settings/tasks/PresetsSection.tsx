import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useId, useRef, useState } from 'react'

import type { AgentStatus, Preset } from '@althar/contracts'
import { Icon } from '@althar/ui/foundations'
import { Button, Field, FieldArea, FormRow, Segmented, Switch, Problem } from '@althar/ui/primitives'
import { SettingList, SettingRow } from '@althar/ui/setup'
import { words } from '@althar/words'

import { useGoneAtOnce } from '../../../data/goneAtOnce'
import { canCall } from '../../../data/client'
import { useServices } from '../../../data/Services'
import { ModelChoice, type ModelChoiceProps } from '../../../shared/models/ModelChoice'
import { presetAbout, presetName } from '../../../shared/words/presets'

/*
 * The person's presets (a task is a conversation plus parts, "Presets"):
 * named sets of a task's starting parts, the built-in ones and their own,
 * each with what it holds. Their own, saved from a task or kept from the
 * coordinator's offer, can be edited here, its name, parts and brief, kept
 * to the project of the task it came from or not, and removed. A built-in
 * one names no model; the person can tune its lead, reviewer, their efforts
 * and its brief as their own, and reset it to the built-in. Nobody has to
 * use this page.
 */

type Parts = Preset['parts']
type Choice = ModelChoiceProps['value']

export const presetsText = words.app.settings.presets

const PRESETS = ['presets'] as const

/** A preset's `agent/model` as the model picker takes it, and back; `default` is the agent's own model. */
const choiceOf = (named: string | null, effort: string | null | undefined): Choice | null => {
  if (named === null) return null
  const at = named.indexOf('/')
  const model = at < 0 ? null : named.slice(at + 1)
  return {
    agentId: at < 0 ? named : named.slice(0, at),
    model: model === null || model === 'default' ? null : model,
    effort: effort ?? null,
  }
}
const namedOf = (choice: Choice) => `${choice.agentId}/${choice.model ?? 'default'}`

/** A built-in preset's lead or reviewer, as the person tunes it: picked for each task, or a model of theirs. */
function TunedPick({
  owner,
  agents,
  value,
  onChange,
}: {
  owner: string
  agents: ReadonlyArray<AgentStatus>
  value: Choice | null
  onChange: (choice: Choice | null) => void
}) {
  const first = agents[0]
  if (value === null)
    return (
      <span>
        {presetsText.picked}{' '}
        {first !== undefined && (
          <Button size="small" variant="quiet" onClick={() => onChange({ agentId: first.id, model: null, effort: null })}>
            {presetsText.setOne}
          </Button>
        )}
      </span>
    )
  return (
    <ModelChoice
      owner={owner}
      agents={agents}
      value={value}
      onChange={onChange}
      onRemove={() => onChange(null)}
      variant="field"
      placement="below"
      text={{ remove: presetsText.unset }}
    />
  )
}

/**
 * Whether a row that was saved may close as the save goes through: not once more was written in it, nor where it was
 * closed since and another, or it again, is open.
 */
function useCloses() {
  const writes = useRef(0)
  const open = useRef(true)
  useEffect(() => {
    open.current = true
    return () => void (open.current = false)
  }, [])
  return {
    wrote:
      <V,>(set: (value: V) => void) =>
      (value: V) => {
        writes.current += 1
        set(value)
      },
    /** As Save is pressed; what it gives is asked once it went through. */
    saving: () => {
      const then = writes.current
      return () => open.current && writes.current === then
    },
  }
}

/** A built-in preset, as its row opens to tune it: its lead, reviewer, their efforts and its brief, as the person's own. */
function PresetTuner({
  preset,
  agents,
  onKept,
  onDone,
}: {
  preset: Preset
  agents: ReadonlyArray<AgentStatus>
  onKept: () => void
  onDone: () => void
}) {
  const { client } = useServices()
  const cache = useQueryClient()
  const [lead, setLead] = useState(choiceOf(preset.parts.lead, preset.parts.effort))
  const [reviewer, setReviewer] = useState(choiceOf(preset.parts.reviewer, preset.parts.reviewerEffort))
  const [brief, setBrief] = useState(preset.parts.brief)
  const [failed, setFailed] = useState<string | null>(null)
  const { wrote, saving } = useCloses()
  const ids = useId()
  const save = async () => {
    const closes = saving()
    setFailed(null)
    try {
      await client.tunePreset({
        id: preset.id,
        tuning: {
          lead: lead === null ? null : namedOf(lead),
          effort: lead?.effort ?? null,
          reviewer: reviewer === null ? null : namedOf(reviewer),
          reviewerEffort: reviewer?.effort ?? null,
          brief,
        },
      })
      await cache.invalidateQueries({ queryKey: PRESETS })
      onKept()
      if (closes()) onDone()
    } catch (error) {
      setFailed(error instanceof Error ? error.message : String(error))
    }
  }
  return (
    <div>
      <FormRow label={presetsText.lead} note={lead === null ? presetsText.pickedNote : undefined}>
        <TunedPick owner={presetsText.lead} agents={agents} value={lead} onChange={wrote(setLead)} />
      </FormRow>
      {preset.parts.checked !== 'none' && (
        <FormRow label={presetsText.reviewer} note={reviewer === null ? presetsText.pickedNote : undefined}>
          <TunedPick owner={presetsText.reviewer} agents={agents} value={reviewer} onChange={wrote(setReviewer)} />
        </FormRow>
      )}
      <FormRow label={presetsText.brief} note={presetsText.briefNote} htmlFor={`${ids}-brief`}>
        <FieldArea id={`${ids}-brief`} rows={3} value={brief} onChange={(event) => wrote(setBrief)(event.target.value)} />
      </FormRow>
      {failed !== null && <Problem>{failed}</Problem>}
      {/* oxlint-disable-next-line althar/press-at-once -- A form the runtime checks: it stays open until kept, so a refusal lands in it. */}
      <Button size="small" onClick={() => void save()}>
        {presetsText.save}
      </Button>{' '}
      <Button size="small" variant="quiet" onClick={onDone}>
        {presetsText.cancel}
      </Button>
    </div>
  )
}

const options = <K extends string>(labels: Readonly<Record<K, string>>) =>
  (Object.keys(labels) as Array<K>).map((value) => ({ value, label: labels[value] }))

/** One of the person's presets, as its row opens to edit it. */
function PresetEditor({ preset, onDone }: { preset: Preset; onDone: () => void }) {
  const { client } = useServices()
  const cache = useQueryClient()
  const [name, setName] = useState(preset.name)
  const [parts, setParts] = useState<Parts>(preset.parts)
  const [only, setOnly] = useState(preset.keptTo !== undefined)
  const [failed, setFailed] = useState<string | null>(null)
  const { wrote, saving } = useCloses()
  const ids = useId()
  const set = (patch: Partial<Parts>) => wrote(setParts)({ ...parts, ...patch })
  const save = async () => {
    const closes = saving()
    setFailed(null)
    try {
      await client.editPreset({ id: preset.id, name, parts, ...(preset.from === undefined ? {} : { projectOnly: only }) })
      await cache.invalidateQueries({ queryKey: PRESETS })
      if (closes()) onDone()
    } catch (error) {
      setFailed(error instanceof Error ? error.message : String(error))
    }
  }
  return (
    <div>
      <FormRow label={presetsText.name} htmlFor={`${ids}-name`}>
        <Field id={`${ids}-name`} value={name} maxLength={40} onChange={(event) => wrote(setName)(event.target.value)} />
      </FormRow>
      <FormRow label={presetsText.folder}>
        <Segmented value={parts.folder} onChange={(folder) => set({ folder })} options={options(presetsText.folders)} />
      </FormRow>
      <FormRow label={presetsText.checked}>
        <Segmented value={parts.checked} onChange={(checked) => set({ checked })} options={options(presetsText.checks)} />
      </FormRow>
      <FormRow label={presetsText.end}>
        <Segmented
          value={parts.end ?? 'project'}
          onChange={(end) => {
            if (end !== 'project') return set({ end })
            const { end: _own, ...rest } = parts
            wrote(setParts)(rest)
          }}
          options={options(presetsText.ends)}
        />
      </FormRow>
      <FormRow label={presetsText.shelf}>
        <Segmented value={parts.shelf} onChange={(shelf) => set({ shelf })} options={options(presetsText.shelves)} />
      </FormRow>
      <FormRow label={presetsText.brief} note={presetsText.briefNote} htmlFor={`${ids}-brief`}>
        <FieldArea id={`${ids}-brief`} rows={3} value={parts.brief} onChange={(event) => set({ brief: event.target.value })} />
      </FormRow>
      <p>{presetsText.team(parts.lead, parts.reviewer)}</p>
      {preset.from !== undefined && (
        <FormRow label={presetsText.onlyIn(preset.from)} note={presetsText.onlyInNote}>
          <Switch checked={only} onChange={wrote(setOnly)} label={presetsText.onlyIn(preset.from)} />
        </FormRow>
      )}
      {failed !== null && <Problem>{failed}</Problem>}
      {/* oxlint-disable-next-line althar/press-at-once -- A form the runtime checks (a name another preset has): it stays open until kept, so a refusal lands in it. */}
      <Button size="small" onClick={() => void save()}>
        {presetsText.save}
      </Button>{' '}
      <Button size="small" variant="quiet" onClick={onDone}>
        {presetsText.cancel}
      </Button>
    </div>
  )
}

/**
 * Built-in presets the person reset, shown as built in, naming no model (`asBuilt`), from the frame they pressed Reset
 * (docs/decisions/foundations.md, "The UI is instant"). Each stays so until a read with it untuned lands, so no read from
 * before the reset, however reads overlap, brings its tuning back for a moment; `back` returns one the runtime kept.
 */
function useResetAtOnce(items: ReadonlyArray<Preset> | undefined) {
  const [held, setHeld] = useState<ReadonlySet<string>>(() => new Set())
  // A read with it untuned says it is reset: from then on it is the read's to show.
  if (items !== undefined && held.size > 0) {
    const still = [...held].filter((id) => items.some((one) => one.id === id && one.tuned === true))
    if (still.length !== held.size) setHeld(new Set(still))
  }
  const asBuilt = (one: Preset): Preset => {
    if (!held.has(one.id) || one.asBuilt === undefined) return one
    // The built-in names no model: the names that came with its tuning go with it.
    const { tuned: _tuned, asBuilt: built, leadName: _lead, reviewerName: _reviewer, ...rest } = one
    return { ...rest, parts: built.parts, about: built.about }
  }
  return {
    shown: items === undefined || held.size === 0 ? items : items.map(asBuilt),
    hold: (id: string) => setHeld((was) => new Set([...was, id])),
    back: (id: string) =>
      setHeld((was) => {
        const next = new Set(was)
        next.delete(id)
        return next
      }),
  }
}

export function PresetsSection({ agents = [] }: { agents?: ReadonlyArray<AgentStatus> }) {
  const { client } = useServices()
  const cache = useQueryClient()
  const read = useQuery({ queryKey: PRESETS, queryFn: () => client.listPresets() }).data
  const gone = useGoneAtOnce(read, (preset) => preset.id)
  const reset = useResetAtOnce(gone.shown)
  const presets = reset.shown
  const [editing, setEditing] = useState<string | null>(null)
  const [failed, setFailed] = useState<string | null>(null)
  // What the window's workspace takes from it: a workspace on another computer resets a tuned preset, and leaves removing one of
  // the person's own to them.
  const resets = canCall(client, 'ResetPreset')
  const removes = canCall(client, 'RemovePreset')
  if (presets === undefined) return null
  const own = presets.filter((one) => !one.builtin)
  return (
    <SettingList>
      {failed !== null && <Problem>{failed}</Problem>}
      {presets.map((preset) => (
        <SettingRow
          key={preset.id}
          title={presetName(preset)}
          note={preset.keptTo === undefined ? presetAbout(preset) : presetsText.keptToAbout(preset.keptTo, presetAbout(preset))}
          glyph={<Icon name="list" size={15} />}
          {...(editing === preset.id
            ? {
                under: preset.builtin ? (
                  <PresetTuner
                    preset={preset}
                    agents={agents}
                    // Tuned again: the read is theirs to show, not a reset held from before.
                    onKept={() => reset.back(preset.id)}
                    onDone={() => setEditing(null)}
                  />
                ) : (
                  <PresetEditor preset={preset} onDone={() => setEditing(null)} />
                ),
              }
            : {})}
        >
          {() =>
            preset.builtin ? (
              <>
                <span>{preset.tuned === true ? presetsText.tuned : presetsText.builtIn}</span>
                <Button size="small" variant="quiet" onClick={() => setEditing(editing === preset.id ? null : preset.id)}>
                  {presetsText.tune}
                </Button>
                {preset.tuned === true && resets && (
                  <Button
                    size="small"
                    variant="quiet"
                    onClick={() => {
                      // Back to the built-in at once, until a read with it untuned lands; a refusal brings the tuning back, with a line.
                      setFailed(null)
                      setEditing(null)
                      reset.hold(preset.id)
                      void client
                        .resetPreset({ id: preset.id })
                        .catch((error: unknown) => {
                          reset.back(preset.id)
                          setFailed(error instanceof Error ? error.message : String(error))
                        })
                        .finally(() => void cache.invalidateQueries({ queryKey: PRESETS }))
                    }}
                  >
                    {presetsText.reset}
                  </Button>
                )}
              </>
            ) : (
              <>
                <Button size="small" variant="quiet" onClick={() => setEditing(editing === preset.id ? null : preset.id)}>
                  {presetsText.edit}
                </Button>
                {removes && (
                  <Button
                    size="small"
                    variant="quiet"
                    onClick={() => {
                      // It goes at once and stays gone until a list without it is read; one the runtime kept comes back, with a line.
                      setFailed(null)
                      gone.hide([preset.id])
                      void client
                        .removePreset({ id: preset.id })
                        .catch((error: unknown) => {
                          gone.back(preset.id)
                          setFailed(error instanceof Error ? error.message : String(error))
                        })
                        .finally(() => void cache.invalidateQueries({ queryKey: PRESETS }))
                    }}
                  >
                    {presetsText.remove}
                  </Button>
                )}
              </>
            )
          }
        </SettingRow>
      ))}
      {own.length === 0 && <SettingRow title={presetsText.none}>{() => null}</SettingRow>}
    </SettingList>
  )
}
