/*
 * Moves files as the reorganization's mappings say, and rewrites what names them (mover.ts; docs/decisions/
 * foundations.md, "How the code is laid out").
 *
 *   bun scripts/structure/move.ts [--dry-run] [--issues] [mapping files…]
 *
 * With no mapping named it reads every one in scripts/structure/moves. --dry-run says what it would do and changes
 * nothing. --issues reads the open flaky issues with `gh` and says how to retitle those whose test moved, so its
 * quarantine still finds it. It exits 1 where the run was refused, and nothing moved.
 */
import { command } from './mover'

process.exitCode = command(process.argv.slice(2)) ? 0 : 1
