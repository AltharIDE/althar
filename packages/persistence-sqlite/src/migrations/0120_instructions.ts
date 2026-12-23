import { at, revision, table } from './0001_initial/columns'

/*
 * The person's instructions, in their own words, which every coordinator and lead is given in its brief (the runtime's
 * `policy/instructions.ts`): one set for every project, and one for each project. A set is found by whose it is, its
 * scope (`everywhere`, `project`), and which of that scope (`scope_id`: nothing for every project's, the project's id
 * for a project's). The scopes aren't listed here, so a layer to come, as a preset's, is rows of a scope of its own,
 * with no change to this table or to what it holds. Taken away, a set keeps its row, empty.
 */
export const statements: ReadonlyArray<string> = [
  table(
    'instructions',
    [
      'scope TEXT NOT NULL CHECK (length(scope) > 0)',
      'scope_id TEXT NOT NULL',
      'body TEXT NOT NULL',
      'changed_by_actor_id TEXT NOT NULL REFERENCES actors (id)',
      at('changed_at'),
      revision,
    ],
    ['PRIMARY KEY (scope, scope_id)'],
  ),
]
