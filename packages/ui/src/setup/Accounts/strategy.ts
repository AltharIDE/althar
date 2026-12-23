import { words } from '@althar/words'

/** How new conversations choose among an agent's allowed accounts. */
export type AccountStrategy = 'first' | 'most_room' | 'least_room' | 'random' | 'in_order'

export const accountStrategies: Record<AccountStrategy, { label: string; note: string }> = words.kit.setup.accountStrategies
