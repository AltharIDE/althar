import { at, table } from './0001_initial/columns'

/*
 * The agents the person turned off as a whole, kept for the profile, beside the models they switched off (0014): no plan,
 * fallback, hand-on, review or aside goes to one, and no picker offers its models, until it is turned on again. Its models
 * switched off one by one stay as they were, for when it is.
 */
export const statements: ReadonlyArray<string> = [table('agent_blocks', ['agent_id TEXT PRIMARY KEY', at('updated_at')])]
