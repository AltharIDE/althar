/** The agent's own command, sent bare as a turn of its own. */
export const COMPACT = '/compact'

/** Only ask agents whose ACP adapters run the command (the registry's `strategy.compacts`). Others can compact on their own. */
export const canCompact = (definition: { readonly strategy: { readonly compacts: boolean } }) => definition.strategy.compacts

/** The lead's token limit also covers large windows. */
export const contextFull = (context: { readonly used: number; readonly size: number } | null, lead: boolean) =>
  context !== null && context.size > 0 && context.used >= Math.min(context.size * 0.8, lead ? 200_000 : Infinity)
