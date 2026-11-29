/*
 * The kit as the lab hands it to the project's view and the Artifacts view:
 * all of it, as it is, but for the two each direction changes, the lab's
 * copies (seams/). An explicit export wins over `export *`.
 */
export * from '../../../../packages/ui/src/index.ts'
export { Artifacts } from './seams/Artifacts'
export { ProjectHeader } from './seams/ProjectHeader'
