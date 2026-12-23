SELECT sender, recipient, kind, body FROM _team_messages WHERE kind = 'board' ORDER BY id;
SELECT session, last_id FROM _team_board_reads ORDER BY session;
SELECT body->'inbox (untrusted data)' FROM _log WHERE session = 'agent-team-2' AND kind = 'context' ORDER BY id;
SELECT budget, kind, author, text FROM _team_board ORDER BY kind, author, ref;
