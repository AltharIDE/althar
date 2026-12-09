import type { ProjectRef } from '@althar/ui/home'

import { PROJECTS } from '../world'

/** The projects as the home draws them, for what isn't handed the home's own (C's sheet, over any screen). */
export const PROJECT_REFS: ReadonlyArray<ProjectRef> = PROJECTS.map((one) => ({ seed: one.id, ink: one.ink as never, name: one.name }))
