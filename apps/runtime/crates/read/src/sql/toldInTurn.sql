-- Of these threads, those the person said something in that is still to be delivered.
SELECT DISTINCT i.thread_id FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
WHERE i.thread_id IN (SELECT value FROM json_each(?1)) AND i.state = 'queued' AND a.kind = 'person'
