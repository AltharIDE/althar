/*
 * The MCP servers a thread's lead lacked on its worker as it last started, as the worker and the sorted names, in
 * one value to compare: the thread says a set is missing once, and again only when it changes. None where nothing
 * was missing, or it didn't start on a worker.
 */
export const statements: ReadonlyArray<string> = [`ALTER TABLE threads ADD COLUMN worker_mcp_missing TEXT`]
