-- The threads with their latest item.
CREATE TABLE IF NOT EXISTS threads (
  id TEXT PRIMARY KEY NOT NULL,
  title VARCHAR(200) DEFAULT 'Untitled',
  made_at INTEGER NOT NULL CHECK (made_at > 0),
  score REAL DEFAULT 1.5e2
);

/* A view over them. */
WITH latest AS (
  SELECT thread_id, MAX(at) AS at
  FROM items
  WHERE kind IN ('reply', 'tool') AND deleted IS NULL
  GROUP BY thread_id
)
SELECT t.id, t.title, COUNT(*) AS n, COALESCE(l.at, 0) AS last
FROM threads AS t
LEFT JOIN latest l ON l.thread_id = t.id
WHERE t.title LIKE '%fix%' OR t.id = $1
ORDER BY last DESC NULLS LAST
LIMIT 20 OFFSET 0;

INSERT INTO threads (id, title, made_at) VALUES ('a', 'It''s here', 1700000000)
ON CONFLICT (id) DO UPDATE SET title = excluded.title;
UPDATE threads SET score = score * 2 WHERE id <> 'b';
DELETE FROM items WHERE at < strftime('%s', 'now') - 86400;
