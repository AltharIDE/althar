-- 0057_issue_fields: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
ALTER TABLE issue_drafts ADD COLUMN fields TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(fields));

-- statement 2
ALTER TABLE issue_drafts ADD COLUMN direct INTEGER NOT NULL DEFAULT 0 CHECK (direct IN (0, 1));

-- statement 3
ALTER TABLE issue_drafts ADD COLUMN left_off TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(left_off));

-- statement 4
ALTER TABLE external_links ADD COLUMN part_of INTEGER NOT NULL DEFAULT 0 CHECK (part_of IN (0, 1));

-- statement 5
INSERT INTO project_notes (id, project_id, body, created_by_actor_id, created_at)
    SELECT 'note_' || lower(hex(randomblob(16))), p.project_id,
      'Change issues at once, without a card to apply first.',
      (SELECT id FROM actors WHERE kind = 'person' ORDER BY rowid LIMIT 1),
      strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
    FROM policies p
    WHERE p.revision = (SELECT max(q.revision) FROM policies q WHERE q.project_id = p.project_id)
      AND json_extract(p.rules, '$.changeIssues') = 1
      AND EXISTS (SELECT 1 FROM actors WHERE kind = 'person');
