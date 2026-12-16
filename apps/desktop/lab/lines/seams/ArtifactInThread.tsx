import { groupIn } from '../group'
import { GroupLine } from '../Lines'

export { NewestArtifacts, newestArtifacts } from '../../../src/renderer/features/canvases/ArtifactInThread'

/** The only artifacts of the lab's threads are its groups' lines. */
export const ArtifactInThread = ({ artifact }: { id: string; artifact: unknown }) => <GroupLine group={groupIn(artifact)} />
