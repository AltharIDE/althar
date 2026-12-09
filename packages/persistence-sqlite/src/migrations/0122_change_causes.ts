/*
 * Who and why beside each change (docs/plans/sync.md, 1.1): the actor a change was made by and the command that caused
 * it, kept in a row of its own beside the change, by its cursor, as its place in its log is (0121), never as columns of
 * `change_log`, which is never trimmed and whose new column would read every row as it was added (0112). The ledger
 * writes it from the change's cause: a fact's own actor and command, else the command being answered as the change is
 * made. A change with no row is Althar's own work, its agents' writes as they stream among it: none is written for
 * them, so a streamed chunk costs no more than it did. A client lets a press it holds go once a change names its command.
 *
 * Like the places, the causes name their changes by cursor without a foreign key: they are written in the statement
 * after the change, which no one removes, and a check of what points at nothing would read every row as the store opens.
 *
 * And the kinds of change a client hears of that were logged nowhere before (docs/research/what-spans-projects.md,
 * "Written but logged nowhere"): the person's model preferences (an agent or a model turned off, a model's default
 * effort), their presets (a built-in one tuned or reset, one of their own saved, edited or removed), and the devices
 * paired with the home, or revoked. What else that census lists goes on as a `setting`, which already is one.
 */
export const statements: ReadonlyArray<string> = [
  `CREATE TABLE change_log_causes (
    -- The change, by its cursor in change_log.
    cursor INTEGER PRIMARY KEY,
    -- Who made it: the person, an agent by its actor, or Althar.
    actor_id TEXT NOT NULL CHECK (substr(actor_id, 1, 4) = 'act_' AND length(actor_id) = 36 AND substr(actor_id, 5) NOT GLOB '*[^0-9a-f]*'),
    -- The command that caused it, where one did.
    command_id TEXT CHECK (substr(command_id, 1, 4) = 'cmd_' AND length(command_id) = 36 AND substr(command_id, 5) NOT GLOB '*[^0-9a-f]*')
  ) STRICT`,
  "INSERT INTO vocab_aggregate_type (word) VALUES ('model_preference'), ('preset'), ('client_device')",
]
