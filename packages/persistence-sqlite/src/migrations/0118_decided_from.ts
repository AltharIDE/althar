/*
 * Where an answer was given, as a message keeps where it was said (0054): the kind of client it came over (the window, a
 * paired device, the socket, or the command line's own task, which is served as a window), or `internal` for what
 * Althar's rules or the coordinator decided, and the device it came from. The person is the decision's actor already. A
 * decision from before this says neither.
 */
export const statements: ReadonlyArray<string> = [
  "ALTER TABLE decisions ADD COLUMN sender_kind TEXT CHECK (sender_kind IN ('window', 'paired_device', 'socket', 'command_line', 'internal'))",
  'ALTER TABLE decisions ADD COLUMN sender_device_id TEXT REFERENCES devices (id)',
]
