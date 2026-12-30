SELECT p.id, p.name, p.slug, p.ink,
        (SELECT max(at) FROM (SELECT created_at AS at FROM tasks WHERE project_id = p.id
          UNION ALL SELECT settled_at FROM tasks WHERE project_id = p.id AND settled_at IS NOT NULL)) AS last_work_at,
        coalesce(
          (SELECT f.path FROM project_folders f WHERE f.project_id = p.id AND f.device_id = ?1),
          (SELECT l.path FROM repository_bindings b JOIN repository_locations l ON l.binding_id = b.id
            WHERE b.project_id = p.id AND l.device_id = ?1 ORDER BY b.created_at, b.rowid LIMIT 1)
        ) AS repository,
        (SELECT json_group_array(name) FROM (SELECT b.display_name AS name FROM repository_bindings b
          WHERE b.project_id = p.id AND b.detached_at IS NULL ORDER BY b.created_at, b.rowid)) AS repositories,
        (SELECT count(*) FROM tasks t WHERE t.project_id = p.id) AS tasks,
        (SELECT count(*) FROM provider_sessions s WHERE s.project_id = p.id AND s.state IN ('starting', 'active', 'waiting_approval', 'cancelling')) AS running,
        -- Its tasks at work: one of its agents in a turn that isn't waiting on the person's answer, or waiting for its
        -- account's usage to reset (agentsAtWork), or a step of its latest run held for a usage limit. Never a run that only
        -- says it runs: an idle chat or lead waiting on the person, or a session that died or never answered, has no agent at work.
        (SELECT count(*) FROM tasks k
          WHERE k.project_id = p.id AND k.state NOT IN ('done', 'abandoned')
            AND (k.id IN (SELECT h.task_id FROM provider_sessions s JOIN threads h ON h.id = s.thread_id
                WHERE s.id IN (SELECT value FROM json_each('[]')) AND s.state <> 'waiting_approval')
              OR k.id IN (SELECT value FROM json_each('[]'))
              OR EXISTS (SELECT 1 FROM runs r JOIN workflow_executions e ON e.run_id = r.id JOIN nodes n ON n.execution_id = e.id
                JOIN node_attempts a ON a.node_id = n.id
                WHERE r.id = (SELECT id FROM runs WHERE task_id = k.id ORDER BY created_at DESC, rowid DESC LIMIT 1) AND r.state = 'running'
                  AND a.state = 'held' AND a.hold_reason = 'usage_limit'))) AS working,
        coalesce((SELECT json_extract(r.rules, '$.usageLimit') FROM policies r WHERE r.project_id = p.id ORDER BY r.revision DESC LIMIT 1), 'move') AS usage_limit,
        coalesce((SELECT json_extract(r.rules, '$.accounts.rotate') FROM policies r WHERE r.project_id = p.id ORDER BY r.revision DESC LIMIT 1), 1) AS rotate_accounts,
        (SELECT json_extract(r.rules, '$.accounts.only') FROM policies r WHERE r.project_id = p.id ORDER BY r.revision DESC LIMIT 1) AS only_accounts,
        (SELECT t.id FROM threads t WHERE t.project_id = p.id AND t.kind = 'coordinator' AND t.owner_actor_id = ?2) AS coordinator_thread_id
      FROM projects p WHERE p.archived_at IS NULL AND p.kind = 'repository'
      ORDER BY p.created_at DESC, p.id DESC
