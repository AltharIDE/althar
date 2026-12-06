/*
 * What the person said, from their window or a paired device, that a turn took and gave back as its agent's service was
 * out of reach: it waits for their own word (their next message, their Try again, their switch), whatever else starts,
 * resumes or tries the thread again, as a socket's message, start or goal, or a restart. Kept on the input, so no session
 * that starts later lets it go. One held so as this is made, waiting since its turn failed, is marked too.
 */
export const statements: ReadonlyArray<string> = [
  `ALTER TABLE user_inputs ADD COLUMN held_for_person INTEGER NOT NULL DEFAULT 0 CHECK (held_for_person IN (0, 1))`,
  `UPDATE user_inputs SET held_for_person = 1 WHERE state = 'queued' AND sender_kind IN ('window', 'paired_device')
    AND EXISTS (SELECT 1 FROM turn_delivery_inputs di JOIN turn_deliveries d ON d.id = di.delivery_id
      WHERE di.user_input_id = user_inputs.id AND d.state = 'failed' AND d.error_class = 'transient')`,
]
