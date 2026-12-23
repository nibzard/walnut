SELECT json_extract(u.body,'$'), (SELECT body->>'answer' FROM _log WHERE turn=u.id AND kind='end') FROM _log u WHERE u.kind='user' ORDER BY u.id;
SELECT l.turn, i.value->>'state', i.value->>'reason' FROM _log l, json_each(l.body) i WHERE l.kind='direct' AND i.value->>'type'='dispatch' ORDER BY l.id;
SELECT count(*) FROM _decisions WHERE call_id LIKE 'internal:direct-match:%' AND length(call_id)=86;
SELECT count(*) FROM _decisions WHERE call_id LIKE 'internal:direct-fit:%' AND length(call_id)=84;
