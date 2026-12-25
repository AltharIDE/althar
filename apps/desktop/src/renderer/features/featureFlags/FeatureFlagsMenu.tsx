import { primaryDown } from '@althar/ui/foundations'
import { Dialog, FormRow, Problem, Switch } from '@althar/ui/primitives'
import { words } from '@althar/words'
import { useEffect, useState } from 'react'

import { FEATURE_FLAGS, type FeatureFlag, type FeatureFlags } from '../../../main/preferences/featureFlags'
import { usePress } from '../../data/press'
import { useServices } from '../../data/Services'
import { useFeatures } from '../../shared/window/features'

/*
 * The Feature flags menu, in a build from source only: ⌘⌥⇧F (Ctrl+Alt+Shift+F elsewhere) opens it, in any window
 * of this computer's, and each flag is a switch, kept for the next launch and acted on at once, in the runtime and in
 * every window (main/preferences/featureFlags.ts). A packaged app is never handed a way to change a flag, so this
 * draws nothing there and its shortcut does nothing.
 */

const w = words.app.settings.featureFlags

export const featureFlagsText = {
  ...w,
  flags: w.flags satisfies Record<FeatureFlag, { readonly label: string; readonly note: string }>,
}

/** ⌘⌥⇧F, Ctrl+Alt+Shift+F off a Mac. */
const isShortcut = (event: KeyboardEvent) => primaryDown(event) && event.altKey && event.shiftKey && event.code === 'KeyF'

export function FeatureFlagsMenu() {
  const { host } = useServices()
  const set = host.features?.set
  const [open, setOpen] = useState(false)
  useEffect(() => {
    if (set === undefined) return
    const onKey = (event: KeyboardEvent) => {
      if (!isShortcut(event)) return
      event.preventDefault()
      setOpen((now) => !now)
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [set])
  if (set === undefined || !open) return null
  return <FlagsDialog set={set} onClose={() => setOpen(false)} />
}

function FlagsDialog({ set, onClose }: { set: (flag: FeatureFlag, on: boolean) => Promise<FeatureFlags>; onClose: () => void }) {
  const flags = useFeatures()
  // What the person just switched, shown at once until main has kept it and every window hears it.
  const [shown, setShown] = useState<Partial<FeatureFlags>>({})
  const [failed, setFailed] = useState(false)
  const press = usePress({ latest: true })
  const toggle = (flag: FeatureFlag, on: boolean) =>
    void press({
      show: () => {
        setFailed(false)
        setShown((now) => ({ ...now, [flag]: on }))
      },
      send: () => set(flag, on),
      kept: () => setShown(({ [flag]: _kept, ...rest }) => rest),
      back: () => {
        setShown(({ [flag]: _taken, ...rest }) => rest)
        setFailed(true)
      },
    })
  return (
    <Dialog title={featureFlagsText.title} description={featureFlagsText.description} onClose={onClose}>
      {FEATURE_FLAGS.map((flag) => {
        const named = featureFlagsText.flags[flag]
        return (
          <FormRow key={flag} label={named.label} note={named.note}>
            <Switch checked={shown[flag] ?? flags[flag]} onChange={(on) => toggle(flag, on)} label={named.label} />
          </FormRow>
        )
      })}
      {failed && <Problem>{featureFlagsText.failed}</Problem>}
    </Dialog>
  )
}
