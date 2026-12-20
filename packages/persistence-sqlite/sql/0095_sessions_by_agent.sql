-- 0095_sessions_by_agent: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE INDEX provider_sessions_by_agent ON provider_sessions (agent_id, started_at);
