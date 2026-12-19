SELECT session, turn, body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT id, skill, turn, frozen, verified, holdout FROM _proposals ORDER BY id;
SELECT count(*) FROM items;
