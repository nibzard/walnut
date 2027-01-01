WITH message_photos AS NOT MATERIALIZED (
  SELECT a.*, coalesce((
    SELECT l.body->>'message' FROM _log l
    WHERE l.turn=a.turn_id AND l.kind='photo' AND l.body->>'artifact'=a.id
  ),a.turn_id) AS message
  FROM _artifacts a WHERE lower(a.format) IN ('jpg','jpeg','png','webp','gif')
)
