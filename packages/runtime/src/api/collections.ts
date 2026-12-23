import type { ApiHandlers } from '@althar/contracts'
import { Effect } from 'effect'

import { Queries } from '../read/queries/queries'
import type { ApiKit } from './kit'

/**
 * Collections read in one call (docs/plans/sync.md, 2.2): the loads a client gathered, each read on the readers as the
 * feed makes its members, with where each log stood, which a client watches from where it has no place yet.
 */
export const collectionsHandlers = ({ api, positioned }: ApiKit) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    return {
      GetCollections: ({ collections }) => api(positioned(queries.collections(collections))),
    } satisfies Partial<ApiHandlers>
  })
