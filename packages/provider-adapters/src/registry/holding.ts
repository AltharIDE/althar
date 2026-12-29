import type { AgentDefinition } from './registry'

/**
 * The options a session holds at a value for its life (the registry's
 * `options.held`), and for a role that only reads, its mode option at the
 * reader's mode, so an agent that moves itself out of it is put back.
 */
export const heldFor = (definition: AgentDefinition, reads: boolean): { readonly held?: Readonly<Record<string, string>> } => {
  const reader = reads ? definition.modes.reader : null
  const held = { ...definition.options.held, ...(reader === null ? {} : { [definition.options.mode]: reader }) }
  return Object.keys(held).length === 0 ? {} : { held }
}
