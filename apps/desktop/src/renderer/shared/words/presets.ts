import { BUILT_IN_PRESETS, type Preset } from '@althar/contracts'
import { words } from '@althar/words'

import { device } from './device'

/*
 * A preset as the app says it. A built-in one is named by its id in the language in use; the person's own keeps the name
 * they gave it. What it holds is said from its parts, its models named as the workspace names them; from an older workspace that
 * names none, as the workspace said it. The English name stays what a plan records and a preset is applied by.
 */

const builtInOf = (id: string) => (Object.hasOwn(BUILT_IN_PRESETS, id) ? BUILT_IN_PRESETS[id as keyof typeof BUILT_IN_PRESETS] : undefined)

/** A preset's name, as the app says it. */
export const presetName = (preset: Pick<Preset, 'id' | 'name' | 'builtin'>): string => {
  const built = preset.builtin ? builtInOf(preset.id) : undefined
  return built === undefined ? preset.name : words.app.settings.presets.builtIns[built.words]
}

/**
 * A preset a plan names, by the name it records, as the app says it: a built-in one's in the language in use. A preset of
 * the person's that shares a built-in's name is the built-in, as the runtime finds it by that name.
 */
export const presetNameOf = (name: string): string => {
  const built = Object.values(BUILT_IN_PRESETS).find((one) => one.name.toLowerCase() === name.trim().toLowerCase())
  return built === undefined ? name : words.app.settings.presets.builtIns[built.words]
}

/** What a set of parts holds, in a line, its lead and reviewer named as given (null where they're picked for each task). */
export const partsAbout = (parts: Preset['parts'], lead: string | null, reviewer: string | null): string =>
  words.app.settings.presets.about({
    folder: parts.folder,
    checked: parts.checked,
    end: parts.end ?? 'project',
    device: device.this,
    lead,
    effort: parts.effort ?? null,
    reviewer,
    reviewerEffort: parts.reviewerEffort ?? null,
  })

/**
 * What a preset holds, in a line; as the workspace said it where it names a lead or reviewer the workspace didn't name. A name is
 * said only where its parts name that model: parts that pick for each task say so, whatever names came with them.
 */
export const presetAbout = (preset: Pick<Preset, 'parts' | 'about' | 'leadName' | 'reviewerName'>): string => {
  const { parts } = preset
  const reviewed = parts.reviewer != null && parts.checked !== 'none'
  if ((parts.lead != null && preset.leadName === undefined) || (reviewed && preset.reviewerName === undefined)) return preset.about
  return partsAbout(parts, parts.lead == null ? null : (preset.leadName ?? null), reviewed ? (preset.reviewerName ?? null) : null)
}
