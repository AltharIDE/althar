/*
 * Who said a goal's objective, by the client that set or changed it: the
 * person's own window, a device paired to give their word, or a socket,
 * which gives none of it, so its goal drives the lead as its messages do.
 * A goal set before this was kept has none: only the person's own clients
 * set goals then, or the coordinator on their message.
 */
export const statements: ReadonlyArray<string> = [
  `ALTER TABLE thread_goals ADD COLUMN set_by TEXT CHECK (set_by IN ('window', 'paired_device', 'socket'))`,
]
