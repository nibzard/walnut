SELECT session, turn, kind FROM _log WHERE kind IN ('user','end') AND session NOT LIKE '2%' ORDER BY id;
SELECT session, owner='other' FROM _runs WHERE session NOT LIKE '2%' ORDER BY session;
