/*
 * The kit's helpers a consumer uses too, @althar/ui/lib: a thread that
 * follows its end, its virtual list, text paced as it streams, a command at
 * a glance, list motion, the kit's timings and a title as it is typed.
 */

export { useStickToBottom } from './stick'
export { bringItemIntoView, virtualThreadIn, type VirtualStop, type VirtualThread } from './virtual'
export { Pacer, usePacedText } from './pace'
export * from './commandGlance'
export { ListMotion } from './ListMotion'
/* The kit's timings, for motion the app writes itself (ADR-069): the search palette's morphs. */
export { MOTION, reducedMotion, SCALE } from './motion'
export { useTypedTitle } from './typedTitle'
