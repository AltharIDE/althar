-- 0113_held_for_person: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
ALTER TABLE user_inputs ADD COLUMN held_for_person INTEGER NOT NULL DEFAULT 0 CHECK (held_for_person IN (0, 1));

-- statement 2
UPDATE user_inputs SET held_for_person = 1 WHERE state = 'queued' AND sender_kind IN ('window', 'paired_device')
    AND EXISTS (SELECT 1 FROM turn_delivery_inputs di JOIN turn_deliveries d ON d.id = di.delivery_id
      WHERE di.user_input_id = user_inputs.id AND d.state = 'failed' AND d.error_class = 'transient');
