import type { ComponentProps } from 'react'

import { ArtifactRoom as AppArtifactRoom } from '../../../src/renderer/features/canvases/ArtifactRoom'
import { PairRoom } from '../b/PairRoom'
import { GIFT } from '../data'
import { useLab } from '../state'

export * from '../../../src/renderer/features/canvases/ArtifactRoom'

/** An artifact's room: two of them while neither is chosen (B); then, and for any other, the app's own. */
export function ArtifactRoom(props: ComponentProps<typeof AppArtifactRoom>) {
  const { d, m } = useLab()
  return d === 'b' && m < 3 && props.open.id === GIFT ? <PairRoom onBack={props.onBack} /> : <AppArtifactRoom {...props} />
}
