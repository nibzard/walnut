SELECT session, turn, body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT skill, section, body FROM skills WHERE skill LIKE 't-%' ORDER BY skill, section;
SELECT skill, template, first_draft, second_draft, checked_turn, checks, retired FROM _specializations ORDER BY skill;
SELECT draft, turn, template, value, source FROM _read_examples ORDER BY draft, turn;
SELECT id, turn, query, promoted FROM _team_drafts ORDER BY id;
SELECT draft, turn FROM _team_reuse ORDER BY draft, turn;
SELECT turn, call_id, skill, ok FROM _skill_runs ORDER BY result_id;
SELECT turn, call_id, value FROM _skill_inputs ORDER BY turn, call_id;
