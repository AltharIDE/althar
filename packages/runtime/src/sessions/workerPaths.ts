import type { PermissionRequest } from '@althar/provider-adapters'
import { join } from 'node:path'

import { field, PATH_KEYS } from '../store/tools/toolCalls'

type Moved = (path: string) => string

const record = (value: unknown): value is Readonly<Record<string, unknown>> =>
  typeof value === 'object' && value !== null && !Array.isArray(value)

const inPath = (value: unknown, moved: Moved): unknown => (typeof value === 'string' ? moved(value) : value)

/** The files of a patch, by their paths or each with its own (`pathsOf` in the rules reads both). */
const inChanges = (changes: unknown, moved: Moved): unknown => {
  if (Array.isArray(changes))
    return changes.map((one) => (record(one) && 'path' in one ? { ...one, path: inPath(one['path'], moved) } : one))
  return record(changes) ? Object.fromEntries(Object.entries(changes).map(([path, change]) => [moved(path), change])) : changes
}

const inInput = (input: unknown, moved: Moved): unknown => {
  if (!record(input)) return input
  const named = PATH_KEYS.filter((key) => key in input).map((key) => [key, inPath(input[key], moved)])
  return { ...input, ...Object.fromEntries(named), ...('changes' in input ? { changes: inChanges(field(input, 'changes'), moved) } : {}) }
}

/**
 * A request from a worker, with the files it names under the task's folder there (`there`) named in the folder's place on the
 * workspace (`here`), which is where the rules read them: where it changed, all it named before too. A command's own words stay
 * as they are.
 */
export const onWorkspace = (request: PermissionRequest, there: string, here: string): PermissionRequest => {
  const moved = (path: string) =>
    path === there || path.startsWith(`${there}/`) ? join(here, ...path.slice(there.length).split('/').filter(Boolean)) : path
  const { rawInput, saidPaths, saidInputs, saidLoose, saidAs } = request
  return {
    ...request,
    paths: request.paths.map(moved),
    ...(rawInput === undefined ? {} : { rawInput: inInput(rawInput, moved) }),
    ...(saidPaths === undefined ? {} : { saidPaths: saidPaths.map(moved) }),
    ...(saidInputs === undefined ? {} : { saidInputs: saidInputs.map((input) => inInput(input, moved)) }),
    ...(saidLoose === undefined ? {} : { saidLoose: saidLoose.map((input) => inInput(input, moved)) }),
    ...(saidAs === undefined
      ? {}
      : {
          saidAs: saidAs.map((one) =>
            one.inputs === undefined ? one : { ...one, inputs: one.inputs.map((input) => inInput(input, moved)) },
          ),
        }),
  }
}
