import { ArtifactInThread as AppArtifactInThread } from '../../../src/renderer/features/canvases/ArtifactInThread'
import { TwoTakes } from '../a/TwoTakes'
import { ARENA } from '../data'

export * from '../../../src/renderer/features/canvases/ArtifactInThread'

/** An artifact in a thread: the round, where it is one (A); any other, the app's own. */
export function ArtifactInThread(props: Parameters<typeof AppArtifactInThread>[0]) {
  return props.artifact.taskId === ARENA ? <TwoTakes /> : <AppArtifactInThread {...props} />
}
