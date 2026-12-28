SELECT c.id, c.product FROM connections c JOIN connections was ON was.id = ?1
WHERE c.device_id = was.device_id AND c.product = was.product AND c.web_url = was.web_url AND c.state <> 'removed'
  AND (c.id = was.id OR (CASE WHEN was.workspace_key IS NULL THEN c.account_id = was.account_id ELSE c.workspace_key = was.workspace_key END))
ORDER BY c.id = was.id DESC, c.state = 'ready' DESC, c.created_at DESC LIMIT 1
