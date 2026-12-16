import { HalftoneMark } from '@althar/ui/foundations'
import { words } from '@althar/words'

/** The coordinator's signature on its turns, in its conversation and in its asides: its name, with Althar's mark. */
export const coordinatorSigned = {
  voice: words.app.conversation.signed.coordinator,
  mark: <HalftoneMark size={15} rise={false} />,
} as const
