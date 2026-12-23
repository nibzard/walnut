SELECT id, session, turn, body->>'call_id', body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT id, skill, turn, frozen, verified, holdout FROM _proposals ORDER BY id;
SELECT skill, section, body FROM skills WHERE skill = 'count-from' ORDER BY section;
SELECT skill, language, ok FROM _skill_runs ORDER BY rowid;
SELECT count(*) FROM items;
