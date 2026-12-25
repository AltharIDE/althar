/*
 * The kit's helpers a consumer uses too, @althar/ui/lib: a thread that
 * follows its end, its virtual list, text paced as it streams, a command at
 * a glance, list motion, the kit's timings, a title as it is typed and a
 * sentence that places elements.
 */

export { forgetAllHalfWritten } from './dom/halfWritten'
export { inOrder } from './dom/inOrder'
export { useStickToBottom } from './dom/stick'
export { bringItemIntoView, virtualThreadIn, type VirtualStop, type VirtualThread } from './dom/virtual'
export { Pacer, usePacedText } from './motion/pace'
export * from './code/commandGlance'
export { ListMotion } from './motion/ListMotion'
/* The kit's timings, for motion the app writes itself (ADR-069): the search palette's morphs. */
export { MOTION, reducedMotion, SCALE } from './motion/motion'
export { useTypedTitle } from './motion/typedTitle'
